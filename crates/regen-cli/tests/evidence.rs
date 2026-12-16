// SPDX-License-Identifier: Apache-2.0
//! `regen evidence list|read|unpack` through the built binary, against the pinned record
//! (`regen-core/contracts/fixtures/run/s.zip`) and a record this test writes with the library's
//! writer from a real compact conversion. What the commands print is compared with what an
//! ordinary ZIP reader (Python's `zipfile`, through `evidence_zip.py`) reads from the same file,
//! with the independent expansion `regen-core/contracts/fixtures/compact/expand.py`, with the
//! per-unit records of the same conversion, and with a SHA-256 computed here. Standard output and
//! standard error are asserted separately in every case, and every command runs with a temporary
//! directory of its own that is asserted empty after it ends.
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// A new, empty temporary directory for one command.
fn child_temp() -> Fallible<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "regen-evidence-child-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&path)?;
    Ok(path)
}
/// Run `command` with `temp` as its temporary directory and standard input empty; refuse a
/// temporary directory that is not empty afterwards (it is then left in place), else remove it.
fn in_temp(mut command: Command, temp: &Path) -> Fallible<Output> {
    let out = command
        .env("TMPDIR", temp)
        .env("TMP", temp)
        .env("TEMP", temp)
        .stdin(Stdio::null())
        .output()?;
    let left: Vec<_> = fs::read_dir(temp)?
        .filter_map(|e| e.ok().map(|e| e.file_name()))
        .collect();
    if !left.is_empty() {
        return Err(
            format!("the command left {left:?} in its temporary directory {temp:?}").into(),
        );
    }
    fs::remove_dir(temp)?;
    Ok(out)
}
/// `regen` with these arguments, in a temporary directory of its own.
fn regen<S: AsRef<OsStr>>(args: &[S]) -> Fallible<Output> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_regen"));
    command.args(args);
    in_temp(command, &child_temp()?)
}
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `regen evidence` refuses all three commands in a build without the feature, before it reads
/// anything, and names the feature.
#[cfg(not(feature = "evidence-zip"))]
#[test]
fn a_build_without_the_feature_refuses_the_three_commands_and_names_it() -> Fallible<()> {
    let missing = format!("{ROOT}/no-such-record.zip");
    for args in [
        vec!["evidence", "list", missing.as_str()],
        vec!["evidence", "list", missing.as_str(), "--json"],
        vec!["evidence", "read", missing.as_str(), "run.json"],
        vec!["evidence", "read", missing.as_str(), "run.json", "--expand"],
        vec!["evidence", "unpack", missing.as_str(), "--output", "never"],
    ] {
        let out = regen(&args)?;
        let stderr = text(&out.stderr);
        assert_eq!(out.status.code(), Some(3), "{args:?}: {stderr}");
        if args.contains(&"--json") {
            assert!(stderr.is_empty());
            assert!(text(&out.stdout).contains("--features evidence-zip"));
            let document: serde_json::Value = serde_json::from_slice(&out.stdout)?;
            assert_eq!(
                document.pointer("/diagnostics/0/code"),
                Some(&"evidence_zip_unavailable".into())
            );
        } else {
            assert!(
                stderr.starts_with("regen: evidence_zip_unavailable: ")
                    && stderr.contains("--features evidence-zip"),
                "{args:?}: {stderr}"
            );
            assert!(out.stdout.is_empty(), "{args:?}");
        }
    }
    assert!(!Path::new("never").exists());
    Ok(())
}

#[cfg(feature = "evidence-zip")]
mod complete {
    use super::*;
    use regen_core::evidence::{
        Binding, Check, Complete, Inputs, Member, Parameters, Producer, Record, Recording, Run,
        Selection, read::Archive, record_if_requested,
    };
    use serde_json::{Value, json};
    use std::ffi::OsString;

    /// A private directory for one test, removed afterwards.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Fallible<Self> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "regen-evidence-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            // Only this account may change entries in it, whatever the umask.
            #[cfg(unix)]
            fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
            Ok(Self(path))
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            #[cfg(unix)]
            for entry in fs::read_dir(&self.0).into_iter().flatten().flatten() {
                // A read-only parent of a test is made writable again so that it can be removed.
                let _ = fs::set_permissions(
                    entry.path(),
                    std::os::unix::fs::PermissionsExt::from_mode(0o700),
                );
            }
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const PIN: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../regen-core/contracts/fixtures/run/s.zip"
    );
    const HELPER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/evidence_zip.py");
    const CAN_UNPACK: bool = cfg!(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple"
    ));
    const EXPANDED: [&str; 4] = [
        "format-source-units.json",
        "format-output-units.json",
        "format-dispositions.json",
        "format-provenance.json",
    ];

    fn python() -> String {
        std::env::var("REGEN_TEST_PYTHON").unwrap_or_else(|_| {
            if Command::new("python3")
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
            {
                "python3".into()
            } else {
                "python".into()
            }
        })
    }
    /// `evidence_zip.py` with these arguments; its standard output.
    fn helper(args: &[&OsStr]) -> Fallible<Vec<u8>> {
        let out = Command::new(python())
            .args(["-I", "-B", HELPER])
            .args(args)
            .output()?;
        if !out.status.success() {
            return Err(format!("evidence_zip.py {args:?}: {}", text(&out.stderr)).into());
        }
        Ok(out.stdout)
    }
    /// A ZIP's members by name, with their bytes, in ZIP order.
    type Members = Vec<(String, Vec<u8>)>;
    /// Every member of a ZIP as Python's `zipfile` reads it, in ZIP order.
    fn zip_members(zip: &Path, scratch: &Path) -> Fallible<Members> {
        let dir = scratch.join(format!(
            "members-{}",
            zip.file_name().and_then(OsStr::to_str).unwrap_or("zip")
        ));
        fs::create_dir(&dir)?;
        let names: Vec<String> = serde_json::from_slice(&helper(&[
            OsStr::new("members"),
            zip.as_os_str(),
            dir.as_os_str(),
        ])?)?;
        let mut members = Vec::new();
        for (at, name) in names.into_iter().enumerate() {
            members.push((name, fs::read(dir.join(at.to_string()))?));
        }
        Ok(members)
    }
    fn member<'a>(members: &'a [(String, Vec<u8>)], name: &str) -> Fallible<&'a [u8]> {
        Ok(members
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, bytes)| bytes.as_slice())
            .ok_or(format!("no member {name}"))?)
    }
    /// The SHA-256 of a file, computed here.
    fn digest(path: &Path) -> Fallible<(u64, String)> {
        let bytes = fs::read(path)?;
        Ok((bytes.len() as u64, regen_core::sha256(&bytes)))
    }

    /// A record written by the library's writer around a real compact conversion of
    /// `toml-compatible.json`, beside the expanded rows of the same conversion: the record's path and
    /// the directory of the expanded rows. `convert --evidence complete` keeps the conversion's compact
    /// records in its own record; `read --expand` gives their expanded forms. That
    /// an expansion equals the per-unit records of the same evaluation is shown in-tree
    /// (`complete_rows_expand_to_the_per_unit_records_of_the_same_evaluation`): no 2.1 command writes
    /// per-unit records.
    fn written_record(scratch: &Path) -> Fallible<(PathBuf, PathBuf)> {
        fs::copy(
            format!("{ROOT}/examples/transformations/inputs/toml-compatible.json"),
            scratch.join("input.json"),
        )?;
        let run = |args: &[&str]| -> Fallible<Vec<u8>> {
            let out = Command::new(env!("CARGO_BIN_EXE_regen"))
                .current_dir(scratch)
                .args(args)
                .output()?;
            if !out.status.success() {
                return Err(format!("{args:?}: {}", text(&out.stderr)).into());
            }
            Ok(out.stdout)
        };
        run(&[
            "convert",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "input.json",
            "--output",
            "converted",
            "--evidence",
            "complete",
        ])?;
        let out = scratch.join("compact");
        if CAN_UNPACK {
            run(&[
                "evidence",
                "unpack",
                "converted/regen-evidence.zip",
                "--output",
                "compact",
            ])?;
        } else {
            let mut archive = Archive::open(fs::File::open(
                scratch.join("converted/regen-evidence.zip"),
            )?)?;
            fs::create_dir(&out)?;
            for name in EXPANDED.into_iter().chain([
                "format-inventory.json",
                "native-observation.json",
                "run.json",
            ]) {
                archive.read(name, &mut fs::File::create(out.join(name))?)?;
            }
        }
        fs::copy(
            scratch.join("converted/result.toml"),
            out.join("result.toml"),
        )?;
        fs::create_dir(scratch.join("per"))?;
        for name in ["format-dispositions.json", "format-provenance.json"] {
            let expanded = run(&[
                "evidence",
                "read",
                "converted/regen-evidence.zip",
                name,
                "--expand",
            ])?;
            fs::write(scratch.join("per").join(name), expanded)?;
        }
        let dest = scratch.join("record.zip");
        record_if_requested(Recording::parse("complete")?, |level, inputs| {
            let Recording::Complete(writer) = level else {
                return Err("not the complete level".into());
            };
            write(writer, inputs, &out, &dest)
        })
        .ok_or("no record")??;
        Ok((dest, scratch.join("per")))
    }
    /// Package the compact conversion in `out` as the format stage of a measurement: the conversion's own
    /// bindings, checks and receipt, its five records and its result at the destination the receipt names.
    fn write(writer: Complete, inputs: &Inputs, out: &Path, dest: &Path) -> Fallible<()> {
        let conversion: Value = serde_json::from_slice(&fs::read(out.join("run.json"))?)?;
        let field = |v: &Value, at: &str| -> Fallible<String> {
            Ok(v.pointer(at)
                .and_then(Value::as_str)
                .ok_or(at.to_owned())?
                .to_owned())
        };
        let mut bindings = Vec::new();
        for binding in conversion
            .get("bindings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            bindings.push(Binding::new(
                inputs,
                field(binding, "/role")?,
                field(binding, "/key")?,
                binding.get("bytes").and_then(Value::as_u64),
                field(binding, "/sha256")?,
            ));
        }
        bindings.push(Binding::new(
            inputs,
            "metrics".into(),
            "regen-metrics.json".into(),
            Some(2),
            regen_core::sha256(b"{}"),
        ));
        bindings.sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
        let checks: Vec<Check> =
            serde_json::from_value(conversion.get("checks").cloned().unwrap_or_default())?;
        let selected: Vec<[String; 2]> = serde_json::from_value(
            conversion
                .pointer("/selection/checks")
                .cloned()
                .unwrap_or_default(),
        )?;
        let run = Run::new(
            inputs,
            "regen.measure".into(),
            Selection {
                capacity: "bounded".into(),
                checks: selected,
                evidence: "complete".into(),
                origin: "explicit".into(),
                parameters: Parameters::default(),
                site_capacity: None,
            },
            bindings,
            checks,
        );
        let producer = Producer {
            sha256: regen_core::sha256(b"evidence command test"),
            version: "2.1.0".into(),
        };
        let record = Record::new(inputs, &producer, "regen.measure", &[], &[]);
        let layout: Vec<Member<'_>> = [
            ("format-dispositions.json", "dispositions"),
            ("format-inventory.json", "output-inventory"),
            ("format-output-units.json", "output-unit-table"),
            ("format-provenance.json", "provenance"),
            ("format-source-units.json", "source-unit-table"),
            ("native-observation.json", "native-observation"),
            ("regen-metrics.json", "metrics"),
            ("result.toml", "converted-output"),
            ("run.json", "run"),
        ]
        .into_iter()
        .map(|(path, role)| Member {
            path,
            role,
            stage: "main",
            bytes: None,
        })
        .collect();
        writer.write(dest, record, &run, &layout, |m| {
            Ok(std::io::Cursor::new(if m.role == "metrics" {
                b"{}".to_vec()
            } else {
                fs::read(out.join(m.path)).unwrap_or_default()
            }))
        })?;
        Ok(())
    }

    /// The pinned record and a written one, each with its members as Python reads them.
    struct Records {
        scratch: Scratch,
        records: Vec<(PathBuf, Members)>,
        per: PathBuf,
    }
    fn records() -> Fallible<Records> {
        let scratch = Scratch::new()?;
        let (written, per) = written_record(&scratch.0)?;
        let mut records = Vec::new();
        for path in [PathBuf::from(PIN), written] {
            let members = zip_members(&path, &scratch.0)?;
            records.push((path, members));
        }
        Ok(Records {
            scratch,
            records,
            per,
        })
    }

    /// One row of the text listing: every column but the last padded to its fixed width at most.
    fn text_row(stage: &str, role: &str, path: &str, bytes: &str, sha256: &str) -> String {
        format!("{stage:<5}  {role:<18}  {path:<24}  {bytes:>6}  {sha256}")
    }

    /// `list` prints the file's length and SHA-256 as computed here, the operation and producer
    /// and the manifest's rows as an ordinary ZIP reader reads `manifest.json`, in text and in
    /// JSON, and nothing on standard error.
    #[test]
    fn list_prints_the_opened_file_digest_and_the_manifest_rows() -> Fallible<()> {
        let all = records()?;
        for (path, members) in &all.records {
            let manifest: Value = serde_json::from_slice(member(members, "manifest.json")?)?;
            let rows = manifest
                .get("members")
                .and_then(Value::as_array)
                .ok_or("manifest rows")?;
            let (bytes, sha256) = digest(path)?;
            let shown = path.to_string_lossy();
            // JSON: one document and a newline.
            let out = regen(&[
                OsStr::new("evidence"),
                OsStr::new("list"),
                path.as_os_str(),
                OsStr::new("--json"),
            ])?;
            assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
            assert_eq!(out.stdout.iter().filter(|&&b| b == b'\n').count(), 1);
            assert!(out.stdout.ends_with(b"\n"));
            let document: Value = serde_json::from_slice(&out.stdout)?;
            assert_eq!(
                document,
                json!({
                    "format": "regen.evidence-list/1",
                    "archive": {"bytes": bytes, "sha256": sha256},
                    "operation": manifest.get("operation"),
                    "producer": manifest.get("producer"),
                    "members": rows,
                }),
                "{shown}"
            );
            // Text: the same statements for a person.
            let out = regen(&[OsStr::new("evidence"), OsStr::new("list"), path.as_os_str()])?;
            assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
            let stdout = text(&out.stdout);
            let lines: Vec<&str> = stdout.lines().collect();
            let str_of = |v: &Value, at: &str| -> Fallible<String> {
                Ok(v.pointer(at)
                    .and_then(Value::as_str)
                    .ok_or(at.to_owned())?
                    .to_owned())
            };
            let mut expected = vec![
                format!("Record file {shown}: {bytes} bytes, SHA-256 {sha256}"),
                format!(
                    "Operation {}; producer as the manifest states it: version {}, SHA-256 {}",
                    str_of(&manifest, "/operation")?,
                    str_of(&manifest, "/producer/version")?,
                    str_of(&manifest, "/producer/sha256")?
                ),
                format!(
                    "{} manifest rows in manifest order (manifest.json has no row):",
                    rows.len()
                ),
                text_row("stage", "role", "path", "bytes", "sha256"),
            ];
            for row in rows {
                expected.push(text_row(
                    &str_of(row, "/stage")?,
                    &str_of(row, "/role")?,
                    &str_of(row, "/path")?,
                    &row.get("bytes")
                        .and_then(Value::as_u64)
                        .ok_or("row bytes")?
                        .to_string(),
                    &str_of(row, "/sha256")?,
                ));
            }
            assert_eq!(lines.len(), expected.len(), "{stdout}");
            for (line, want) in lines.iter().zip(&expected) {
                assert_eq!(line, want);
            }
        }
        Ok(())
    }

    /// `read` writes exactly the bytes an ordinary ZIP reader reads for every member, the
    /// manifest included, and nothing else on standard output.
    #[test]
    fn read_writes_every_member_byte_for_byte() -> Fallible<()> {
        let all = records()?;
        for (path, members) in &all.records {
            assert!(members.len() >= 8, "{path:?}");
            for (name, bytes) in members {
                let out = regen(&[
                    OsStr::new("evidence"),
                    OsStr::new("read"),
                    path.as_os_str(),
                    OsStr::new(name),
                ])?;
                assert_eq!(out.status.code(), Some(0), "{name}: {}", text(&out.stderr));
                assert!(out.stderr.is_empty(), "{name}: {}", text(&out.stderr));
                assert!(out.stdout == *bytes, "{name}: the bytes differ");
            }
        }
        Ok(())
    }

    /// `read --expand` of each compact member writes what the independent expansion writes from
    /// the compact members an ordinary ZIP reader reads; for the written record, the expanded
    /// dispositions and provenance are also the per-unit records of the same conversion (the two
    /// digests that name a run's own invocation taken from the compact run), and the expanded
    /// source units are the units of the per-unit dispositions, in order.
    #[test]
    fn expand_writes_the_expanded_forms_of_the_compact_members() -> Fallible<()> {
        let all = records()?;
        for (at, (path, _)) in all.records.iter().enumerate() {
            let independent = all.scratch.0.join(format!("expanded-{at}"));
            fs::create_dir(&independent)?;
            helper(&[
                OsStr::new("expand"),
                path.as_os_str(),
                independent.as_os_str(),
            ])?;
            for name in EXPANDED {
                let out = regen(&[
                    OsStr::new("evidence"),
                    OsStr::new("read"),
                    path.as_os_str(),
                    OsStr::new(name),
                    OsStr::new("--expand"),
                ])?;
                assert_eq!(out.status.code(), Some(0), "{name}: {}", text(&out.stderr));
                assert!(out.stderr.is_empty(), "{name}: {}", text(&out.stderr));
                assert!(
                    out.stdout == fs::read(independent.join(name))?,
                    "{path:?} {name}: the expansion differs from expand.py's"
                );
            }
        }
        let (written, _) = all.records.get(1).ok_or("written record")?;
        let expand = |name: &str| -> Fallible<Vec<u8>> {
            Ok(regen(&[
                OsStr::new("evidence"),
                OsStr::new("read"),
                written.as_os_str(),
                OsStr::new(name),
                OsStr::new("--expand"),
            ])?
            .stdout)
        };
        assert!(
            expand("format-dispositions.json")?
                == fs::read(all.per.join("format-dispositions.json"))?,
            "the expanded dispositions differ from the conversion's own"
        );
        let expanded = text(&expand("format-provenance.json")?);
        let mut per_unit = text(&fs::read(all.per.join("format-provenance.json"))?);
        for name in ["invocation_sha256", "descriptor_sha256"] {
            let value = |record: &str| -> Fallible<String> {
                let at = record.find(&format!("\"{name}\":\"")).ok_or(name)? + name.len() + 4;
                Ok(record.get(at..at + 64).ok_or(name)?.to_owned())
            };
            per_unit = per_unit.replace(&value(&per_unit)?, &value(&expanded)?);
        }
        assert!(
            expanded == per_unit,
            "the expanded provenance differs from the conversion's own"
        );
        let units: Vec<Value> = serde_json::from_slice(&expand("format-source-units.json")?)?;
        let rows: Vec<Value> =
            serde_json::from_slice(&fs::read(all.per.join("format-dispositions.json"))?)?;
        assert!(!units.is_empty());
        assert_eq!(
            rows.iter().map(|row| row.get("unit")).collect::<Vec<_>>(),
            units.iter().map(Some).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// The four roles the command expands are the roles the library expands: every other member,
    /// `manifest.json` included, is refused by the library and by the command, by its path and
    /// role, with nothing on standard output.
    #[test]
    fn expand_of_a_member_without_an_expanded_form_is_refused_by_name() -> Fallible<()> {
        let mut archive = Archive::open(fs::File::open(PIN)?)?;
        let listed: Vec<(String, String)> = archive
            .members()
            .iter()
            .map(|m| (m.path.clone(), m.role.clone()))
            .collect();
        for (path, role) in listed {
            let library = archive.expand(&path, &mut std::io::sink()).is_ok();
            assert_eq!(library, EXPANDED.contains(&path.as_str()), "{path}");
            if library {
                continue;
            }
            let out = regen(&["evidence", "read", PIN, path.as_str(), "--expand"])?;
            assert_eq!(out.status.code(), Some(2));
            assert!(out.stdout.is_empty(), "{path}");
            assert_eq!(
                text(&out.stderr),
                format!(
                    "regen: evidence_expand: {path} (role {role}) has no expanded form; read it without --expand (expanded forms exist for the roles source-unit-table, output-unit-table, dispositions, provenance)\n"
                )
            );
        }
        Ok(())
    }

    /// A path that is not a row (nor `manifest.json`) is refused, the message names
    /// `regen evidence list`, and nothing is written to standard output.
    #[test]
    fn a_path_that_is_not_a_row_is_refused_and_names_list() -> Fallible<()> {
        for path in ["RUN.JSON", "nope.json", "main/run.json", "./run.json", ""] {
            for expand in [false, true] {
                let mut args = vec!["evidence", "read", PIN, path];
                if expand {
                    args.push("--expand");
                }
                let out = regen(&args)?;
                assert_eq!(out.status.code(), Some(2), "{path}");
                assert!(out.stdout.is_empty(), "{path}");
                assert_eq!(
                    text(&out.stderr),
                    format!(
                        "regen: evidence_path: {path:?} is not a member path of this record; regen evidence list {PIN} lists the manifest's rows, and manifest.json is read by that name\n"
                    )
                );
            }
        }
        Ok(())
    }

    /// The entries of a directory tree: relative path with `/` and the file's bytes, directories
    /// with `None`.
    fn tree(root: &Path) -> Fallible<Vec<(String, Option<Vec<u8>>)>> {
        let mut found = Vec::new();
        let mut pending = vec![(root.to_path_buf(), String::new())];
        while let Some((dir, prefix)) = pending.pop() {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = format!(
                    "{prefix}{}",
                    entry.file_name().to_str().ok_or("a non-UTF-8 name")?
                );
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    pending.push((entry.path(), format!("{name}/")));
                    found.push((name, None));
                } else if kind.is_file() {
                    found.push((name, Some(fs::read(entry.path())?)));
                } else {
                    return Err(format!("{name}: neither a file nor a directory").into());
                }
            }
        }
        found.sort();
        Ok(found)
    }

    /// `unpack` writes a new directory whose files are exactly the members, prints the
    /// destination, the members and bytes written and the file's length and SHA-256 as computed
    /// here, and nothing on standard error; an existing or linked destination is refused with
    /// nothing on standard output and the existing entry unchanged.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    #[test]
    fn unpack_writes_the_members_into_a_new_directory() -> Fallible<()> {
        let all = records()?;
        for (at, (path, members)) in all.records.iter().enumerate() {
            let dest = all.scratch.0.join(format!("unpacked-{at}"));
            let out = regen(&[
                OsStr::new("evidence"),
                OsStr::new("unpack"),
                path.as_os_str(),
                OsStr::new("--output"),
                dest.as_os_str(),
            ])?;
            assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
            let (bytes, sha256) = digest(path)?;
            let total: usize = members.iter().map(|(_, b)| b.len()).sum();
            assert_eq!(
                text(&out.stdout),
                format!(
                    "Unpacked into {}: {} members (manifest.json included), {total} bytes\nRecord file {}: {bytes} bytes, SHA-256 {sha256}\n",
                    dest.display(),
                    members.len(),
                    path.display()
                )
            );
            let mut expected: Vec<(String, Option<Vec<u8>>)> = members
                .iter()
                .map(|(name, bytes)| (name.clone(), Some(bytes.clone())))
                .collect();
            expected.sort();
            assert!(
                tree(&dest)? == expected,
                "{dest:?}: the tree is not the members"
            );
            // Again to the same destination: refused, the tree unchanged.
            let again = regen(&[
                OsStr::new("evidence"),
                OsStr::new("unpack"),
                path.as_os_str(),
                OsStr::new("--output"),
                dest.as_os_str(),
            ])?;
            assert_eq!(again.status.code(), Some(2));
            assert!(again.stdout.is_empty());
            assert_eq!(
                text(&again.stderr),
                "regen: run_record: choose a new destination directory\n"
            );
            assert!(tree(&dest)? == expected);
        }
        // A destination name that is a link is not followed.
        let target = all.scratch.0.join("target");
        fs::create_dir(&target)?;
        let linked = all.scratch.0.join("linked");
        std::os::unix::fs::symlink(&target, &linked)?;
        let out = regen(&[
            OsStr::new("evidence"),
            OsStr::new("unpack"),
            OsStr::new(PIN),
            OsStr::new("--output"),
            linked.as_os_str(),
        ])?;
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(
            text(&out.stderr)
                .starts_with("regen: run_record: the destination name is a symbolic link"),
            "{}",
            text(&out.stderr)
        );
        assert_eq!(fs::read_dir(&target)?.count(), 0);
        Ok(())
    }

    /// Where `manifest.json` states the digest of `run.json`: its offset in the manifest.
    fn run_row_digest_offset(members: &[(String, Vec<u8>)]) -> Fallible<usize> {
        let digest = regen_core::sha256(member(members, "run.json")?);
        let manifest = member(members, "manifest.json")?;
        Ok(manifest
            .windows(64)
            .position(|w| w == digest.as_bytes())
            .ok_or("the run row's digest")?)
    }

    /// A record changed in one byte of a member, of the manifest and of the run document, and
    /// otherwise packed again by an ordinary ZIP writer, is refused by every command with the
    /// reader's reason; nothing is written to standard output (`list --json` writes the failure
    /// document) and unpack creates nothing. The same record packed again without the change is
    /// opened, so each refusal is the changed byte's.
    #[test]
    fn one_changed_byte_of_a_member_the_manifest_or_the_run_document_is_refused_by_every_command()
    -> Fallible<()> {
        let scratch = Scratch::new()?;
        let pinned = zip_members(Path::new(PIN), &scratch.0)?;
        let offset = run_row_digest_offset(&pinned)?;
        let capacity = member(&pinned, "run.json")?
            .windows(20)
            .position(|w| w == b"\"capacity\":\"bounded\"")
            .ok_or("the run document's capacity")?
            + 12;
        let changes = [
            ("unchanged", "no-such-member", 0),
            ("member", "format-inventory.json", 0),
            ("manifest", "manifest.json", offset),
            ("run", "run.json", 2),
            ("capacity", "run.json", capacity),
        ];
        let mut reasons = Vec::new();
        for (case, name, at) in changes {
            let changed = scratch.0.join(format!("{case}.zip"));
            helper(&[
                OsStr::new("alter"),
                OsStr::new(PIN),
                changed.as_os_str(),
                OsStr::new(name),
                OsString::from(at.to_string()).as_os_str(),
            ])?;
            let (bytes, sha256) = digest(&changed)?;
            let before = tree(&scratch.0)?;
            let dest = scratch.0.join(format!("{case}-unpacked"));
            let file = changed.as_os_str();
            let runs: [Vec<&OsStr>; 6] = [
                vec![OsStr::new("list"), file],
                vec![OsStr::new("list"), file, OsStr::new("--json")],
                vec![OsStr::new("read"), file, OsStr::new("run.json")],
                vec![OsStr::new("read"), file, OsStr::new("manifest.json")],
                vec![
                    OsStr::new("read"),
                    file,
                    OsStr::new("format-dispositions.json"),
                    OsStr::new("--expand"),
                ],
                vec![
                    OsStr::new("unpack"),
                    file,
                    OsStr::new("--output"),
                    dest.as_os_str(),
                ],
            ];
            for args in runs {
                let mut line = vec![OsStr::new("evidence")];
                line.extend(&args);
                let out = regen(&line)?;
                let stderr = text(&out.stderr);
                if case == "unchanged" {
                    if !CAN_UNPACK && args.first() == Some(&OsStr::new("unpack")) {
                        assert_eq!(out.status.code(), Some(3), "{args:?}: {stderr}");
                        assert!(out.stdout.is_empty());
                        assert_eq!(
                            stderr,
                            "regen: unpack_unavailable: unpack is not available on this platform: read the members one by one, or extract the ZIP with any archive tool, which does not check them against the manifest\n"
                        );
                        assert!(
                            tree(&scratch.0)? == before,
                            "unpack changed the scratch directory"
                        );
                        continue;
                    }
                    assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
                    assert!(out.stderr.is_empty(), "{args:?}: {stderr}");
                    if args.first() != Some(&OsStr::new("read")) {
                        assert!(
                            text(&out.stdout).contains(&format!("{bytes}"))
                                && text(&out.stdout).contains(&sha256),
                            "{args:?}"
                        );
                    }
                    continue;
                }
                assert_eq!(out.status.code(), Some(2), "{case} {args:?}: {stderr}");
                if args.contains(&OsStr::new("--json")) {
                    assert!(stderr.is_empty(), "{case}: {stderr}");
                    let document: Value = serde_json::from_slice(&out.stdout)?;
                    assert_eq!(
                        document.pointer("/diagnostics/0/code"),
                        Some(&"run_record".into())
                    );
                    let message = document
                        .pointer("/diagnostics/0/message")
                        .and_then(Value::as_str)
                        .ok_or("missing failure message")?;
                    reasons.push(format!("{case}\tregen: run_record: {message}\n"));
                } else {
                    assert!(
                        stderr.starts_with("regen: run_record: "),
                        "{case} {args:?}: {stderr}"
                    );
                    assert_eq!(stderr.lines().count(), 1, "{stderr}");
                    assert!(out.stdout.is_empty(), "{case} {args:?}");
                    reasons.push(format!("{case}\t{stderr}"));
                }
            }
            if case != "unchanged" {
                assert!(!dest.exists(), "{case}");
                assert!(
                    tree(&scratch.0)? == before,
                    "{case}: the scratch directory changed"
                );
            }
        }
        // Each change is refused for one reason, whichever command opens it; an unknown capacity
        // name as a rule of the run document.
        reasons.dedup();
        assert_eq!(reasons.len(), 4, "{reasons:?}");
        assert!(
            reasons.iter().any(|r| r
                == "capacity\tregen: run_record: run selection capacity: this record cites counded; read it with a ReGen release that knows it\n"),
            "{reasons:?}"
        );
        if let Ok(table) = std::env::var("REGEN_EVIDENCE_REFUSAL_TABLE") {
            fs::write(table, reasons.join(""))?;
        }
        Ok(())
    }

    /// A file that is not a record, a missing file and a file longer than the archive limit
    /// (a sparse file, no data written) are refused with nothing on standard output and nothing
    /// left in the command's temporary directory: the last with its observed length, before
    /// anything is copied.
    #[test]
    fn a_missing_a_foreign_and_an_oversized_file_are_refused() -> Fallible<()> {
        let scratch = Scratch::new()?;
        let foreign = scratch.0.join("foreign.zip");
        fs::write(&foreign, b"PK not a record")?;
        let oversized = scratch.0.join("oversized.zip");
        fs::File::create(&oversized)?.set_len(regen_core::capacity::RUN_BYTES + 1)?;
        let missing = scratch.0.join("missing.zip");
        let observed = format!(
            "regen: limit_exceeded: {} is {} bytes; a run record is at most {} bytes",
            oversized.display(),
            regen_core::capacity::RUN_BYTES + 1,
            regen_core::capacity::RUN_BYTES
        );
        for (file, code, prefix) in [
            (&missing, 7, "regen: host_io: "),
            (&foreign, 2, "regen: run_record: "),
            (&oversized, 5, observed.as_str()),
        ] {
            for command in ["list", "read", "unpack"] {
                let mut args = vec![
                    OsStr::new("evidence"),
                    OsStr::new(command),
                    file.as_os_str(),
                ];
                match command {
                    "read" => args.push(OsStr::new("run.json")),
                    "unpack" => args.extend([OsStr::new("--output"), OsStr::new("never")]),
                    _ => (),
                }
                let out = regen(&args)?;
                let stderr = text(&out.stderr);
                assert_eq!(
                    out.status.code(),
                    Some(code),
                    "{file:?} {command}: {stderr}"
                );
                assert!(stderr.starts_with(prefix), "{file:?} {command}: {stderr}");
                assert_eq!(
                    stderr
                        .matches("https://regen.critx.ai/guide/workload-size/")
                        .count(),
                    usize::from(code == 5)
                );
                assert!(out.stdout.is_empty(), "{file:?} {command}");
            }
        }
        assert!(!Path::new("never").exists());
        Ok(())
    }

    /// The unpack steps a command can reach from outside, without a hook: the destination's
    /// parent does not exist (refused before anything is created); the parent is read-only (the
    /// staging directory cannot be created); and a limit on open file descriptors, under which
    /// opening or writing the record fails at one of the first descriptors it needs. In every
    /// refused case nothing is on standard output and nothing is left in the parent: no
    /// destination and no staging directory.
    #[cfg(target_os = "linux")]
    #[test]
    fn unpack_failures_reachable_from_the_command_leave_nothing() -> Fallible<()> {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new()?;
        let unpack = |dest: &Path| {
            regen(&[
                OsStr::new("evidence"),
                OsStr::new("unpack"),
                OsStr::new(PIN),
                OsStr::new("--output"),
                dest.as_os_str(),
            ])
        };
        // The parent does not exist.
        let out = unpack(&scratch.0.join("absent/record"))?;
        assert_eq!(out.status.code(), Some(7), "{}", text(&out.stderr));
        assert!(out.stdout.is_empty());
        assert_eq!(
            text(&out.stderr),
            "regen: run_record_io: run record: No such file or directory (os error 2); check the source, output directory and available space\n"
        );
        assert_eq!(fs::read_dir(&scratch.0)?.count(), 0);
        // The parent is read-only, for an account the permission applies to.
        let locked = scratch.0.join("locked");
        fs::create_dir(&locked)?;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555))?;
        let mut outcomes = Vec::new();
        let branch = if fs::create_dir(locked.join("probe")).is_ok() {
            if !superuser()? {
                return Err(
                    "a read-only directory was written by an account that is not the superuser"
                        .into(),
                );
            }
            "skipped: the superuser writes a read-only directory"
        } else {
            let out = unpack(&locked.join("record"))?;
            assert_eq!(out.status.code(), Some(7), "{}", text(&out.stderr));
            assert!(out.stdout.is_empty());
            assert_eq!(
                text(&out.stderr),
                "regen: run_record_io: run record: Permission denied (os error 13); check the source, output directory and available space\n"
            );
            assert_eq!(fs::read_dir(&locked)?.count(), 0);
            "refused: the staging directory could not be created (Permission denied), nothing left"
        };
        eprintln!("read-only parent: {branch}");
        outcomes.push(("read-only parent".to_owned(), branch.to_owned()));
        // Descriptor limits from 4 to 12, set by the shell that starts the command.
        for limit in 4..=12 {
            let parent = scratch.0.join(format!("limit-{limit}"));
            fs::create_dir(&parent)?;
            let dest = parent.join("record");
            let mut command = Command::new("sh");
            command
                .args(["-c", "ulimit -n \"$1\" && shift && exec \"$@\"", "sh"])
                .arg(limit.to_string())
                .arg(env!("CARGO_BIN_EXE_regen"))
                .args(["evidence", "unpack", PIN, "--output"])
                .arg(&dest);
            let out = in_temp(command, &child_temp()?)?;
            let stderr = text(&out.stderr);
            if out.status.success() {
                assert!(out.stderr.is_empty(), "{limit}: {stderr}");
                assert!(dest.join("run.json").is_file(), "{limit}");
                assert_eq!(fs::read_dir(&dest)?.count(), 8, "{limit}");
                outcomes.push((limit.to_string(), "unpacked".to_owned()));
            } else {
                assert_eq!(out.status.code(), Some(7), "{limit}: {stderr}");
                assert!(out.stdout.is_empty(), "{limit}");
                assert!(stderr.contains("Too many open files"), "{limit}: {stderr}");
                assert!(!stderr.contains("staging directory"), "{limit}: {stderr}");
                assert_eq!(fs::read_dir(&parent)?.count(), 0, "{limit}: {stderr}");
                outcomes.push((limit.to_string(), stderr.trim_end().to_owned()));
            }
        }
        if let Ok(table) = std::env::var("REGEN_UNPACK_LIMIT_TABLE") {
            let rows: String = outcomes
                .iter()
                .map(|(limit, outcome)| format!("{limit}\t{outcome}\n"))
                .collect();
            fs::write(table, rows)?;
        }
        // Both outcomes occur: refusals at the lowest limits and success above them.
        assert!(
            outcomes.get(1).is_some_and(|(_, o)| o != "unpacked"),
            "{outcomes:?}"
        );
        assert!(
            outcomes.last().is_some_and(|(_, o)| o == "unpacked"),
            "{outcomes:?}"
        );
        Ok(())
    }

    /// Whether this process runs as the superuser (Linux: the effective user id of
    /// `/proc/self/status`).
    #[cfg(target_os = "linux")]
    fn superuser() -> Fallible<bool> {
        let status = fs::read_to_string("/proc/self/status")?;
        let line = status
            .lines()
            .find(|l| l.starts_with("Uid:"))
            .ok_or("no Uid line")?;
        Ok(line.split_whitespace().nth(2) == Some("0"))
    }

    /// When the destination is published and standard output refuses the result, the refusal
    /// says that the directory exists and names it; the exit is the I/O code and the directory
    /// holds the members.
    #[cfg(target_os = "linux")]
    #[test]
    fn unpack_names_the_published_directory_when_the_result_cannot_be_written() -> Fallible<()> {
        let scratch = Scratch::new()?;
        let dest = scratch.0.join("published");
        let mut command = Command::new(env!("CARGO_BIN_EXE_regen"));
        command
            .args(["evidence", "unpack", PIN, "--output"])
            .arg(&dest)
            .stdout(fs::File::options().write(true).open("/dev/full")?);
        let out = in_temp(command, &child_temp()?)?;
        assert_eq!(out.status.code(), Some(7));
        assert!(out.stdout.is_empty());
        assert_eq!(
            text(&out.stderr),
            format!(
                "regen: stdout: unpacked into {}, which now exists, but the result could not be written to standard output: No space left on device (os error 28)\n",
                dest.display()
            )
        );
        assert_eq!(fs::read_dir(&dest)?.count(), 8);
        Ok(())
    }

    /// A record of many members, one of them with a path of the maximum length (4,096 bytes in
    /// 17 components), is listed one row at a time: every row has the fixed column widths, a
    /// short row is not padded to the long path, and the JSON listing holds every row.
    #[test]
    fn list_writes_fixed_width_rows_for_many_members_and_a_maximal_path() -> Fallible<()> {
        const MEMBERS: usize = 3000;
        let scratch = Scratch::new()?;
        let long = vec!["x".repeat(240); 17].join("/");
        assert_eq!(long.len(), 4096);
        let mut paths: Vec<String> = (0..MEMBERS).map(|i| format!("p/{i:05}.txt")).collect();
        paths.push(long.clone());
        paths.push("run.json".to_owned());
        paths.sort();
        let dest = scratch.0.join("many.zip");
        record_if_requested(
            Recording::parse("complete")?,
            |level, inputs| -> Fallible<()> {
                let Recording::Complete(writer) = level else {
                    return Err("not the complete level".into());
                };
                // Every retained member is bound: one empty product per path.
                let bindings = paths
                    .iter()
                    .filter(|path| *path != "run.json")
                    .map(|path| {
                        Binding::new(
                            inputs,
                            "primary".into(),
                            path.clone(),
                            Some(0),
                            regen_core::sha256(b""),
                        )
                    })
                    .collect();
                let run = Run::new(
                    inputs,
                    "regen.recover".into(),
                    Selection {
                        capacity: "bounded".into(),
                        checks: vec![],
                        evidence: "complete".into(),
                        origin: "explicit".into(),
                        parameters: Parameters::default(),
                        site_capacity: None,
                    },
                    bindings,
                    vec![],
                );
                let producer = Producer {
                    sha256: regen_core::sha256(b"evidence command test"),
                    version: "2.1.0".into(),
                };
                let record = Record::new(inputs, &producer, "regen.recover", &[], &[]);
                let layout: Vec<Member<'_>> = paths
                    .iter()
                    .map(|path| Member {
                        path,
                        role: if path == "run.json" { "run" } else { "primary" },
                        stage: "main",
                        bytes: None,
                    })
                    .collect();
                writer.write(&dest, record, &run, &layout, |_| Ok(std::io::empty()))?;
                Ok(())
            },
        )
        .ok_or("no record")??;
        let out = regen(&[OsStr::new("evidence"), OsStr::new("list"), dest.as_os_str()])?;
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert!(out.stderr.is_empty());
        let stdout = text(&out.stdout);
        let rows: Vec<&str> = stdout.lines().skip(4).collect();
        assert_eq!(rows.len(), MEMBERS + 2);
        let empty = regen_core::sha256(b"");
        let mut long_rows = 0;
        for (row, path) in rows.iter().zip(&paths) {
            let role = if path == "run.json" { "run" } else { "primary" };
            if role == "run" {
                assert!(row.starts_with("main   run   "), "{row}");
                continue;
            }
            assert_eq!(*row, text_row("main", role, path, "0", &empty));
            if path.len() > 24 {
                long_rows += 1;
            } else {
                assert_eq!(row.len(), 5 + 2 + 18 + 2 + 24 + 2 + 6 + 2 + 64, "{row}");
            }
        }
        assert_eq!(long_rows, 1);
        let out = regen(&[
            OsStr::new("evidence"),
            OsStr::new("list"),
            dest.as_os_str(),
            OsStr::new("--json"),
        ])?;
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let document: Value = serde_json::from_slice(&out.stdout)?;
        let listed = document
            .get("members")
            .and_then(Value::as_array)
            .ok_or("members")?;
        assert_eq!(listed.len(), MEMBERS + 2);
        let listed_paths: Vec<&str> = listed
            .iter()
            .filter_map(|m| m.get("path").and_then(Value::as_str))
            .collect();
        assert_eq!(
            listed_paths,
            paths.iter().map(String::as_str).collect::<Vec<_>>()
        );
        Ok(())
    }
}
