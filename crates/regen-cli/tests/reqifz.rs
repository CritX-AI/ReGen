// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "reqif")]

use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

const REQIF: &str =
    include_str!("../../../examples/transformations/inputs/requirements/lock.reqif");
const REQIF_PROFILE: &str = "reqif12-xsd20110401-utf8";
const TEXT: &str = "The controller shall engage the lock within 200 ms of a lock command.";
const DOCUMENT: &str = "Bundle/deep/EXCHANGE.REQIF";
const MANUAL_PATH: &str = "attachments/manual.bin";
const MANUAL_MEMBER: &str = "Bundle/deep/attachments/manual.bin";
const NOTES_MEMBER: &str = "Bundle/notes/inventory.bin";
const MANUAL: &[u8] = b"assembly instructions\0\xff\n";
const NOTES: &[u8] = b"inventory: one booklet\n";
const PACKED: &str = "exchange.reqifz";
const PLAIN: &str = "exchange.reqif";
static NEXT: AtomicU64 = AtomicU64::new(0);

type Fallible<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Directory(PathBuf);
impl Directory {
    fn new() -> Fallible<Self> {
        Self::under(&std::env::temp_dir())
    }

    fn under(parent: &Path) -> Fallible<Self> {
        let path = parent.join(format!(
            "regen-reqifz-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Fallible {
        Ok(fs::write(self.0.join(name), bytes)?)
    }

    fn read(&self, name: &str) -> Fallible<Vec<u8>> {
        Ok(fs::read(self.0.join(name))?)
    }

    fn run(&self, args: &[&str]) -> Fallible<Output> {
        Ok(Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .env_remove("REGEN_EVIDENCE")
            .args(args)
            .arg("--json")
            .output()?)
    }

    fn convert(&self, input: &str, output: &str, extra: &[&str]) -> Fallible<Output> {
        let args = [
            "convert", "--from", "reqif", "--to", "json", "--input", input, "--output", output,
        ];
        self.run(&[args.as_slice(), extra].concat())
    }

    fn python(&self, script: &str, args: &[&str]) -> Fallible<Vec<u8>> {
        let python = std::env::var_os("REGEN_TEST_PYTHON").unwrap_or_else(|| {
            if cfg!(windows) {
                "python".into()
            } else {
                "python3".into()
            }
        });
        let output = Command::new(python)
            .current_dir(&self.0)
            .args(["-I", "-B", "-c", script])
            .args(args)
            .output()?;
        assert!(output.status.success(), "{}", text(&output));
        Ok(output.stdout)
    }
    fn pack(&self, file: &Path, entries: &[(&str, &[u8])], damage_last: bool) -> Fallible {
        let mut args = vec![
            file.to_str().ok_or("non-UTF-8 test path")?,
            if damage_last { "bad" } else { "good" },
        ];
        let inputs: Vec<_> = (0..entries.len()).map(|i| format!("fixture-{i}")).collect();
        for ((member, bytes), source) in entries.iter().zip(&inputs) {
            self.write(source, bytes)?;
            args.extend([*member, source.as_str()]);
        }
        // Damage a byte of the last stored attachment, leaving its checksums and headers intact.
        self.python(
            r#"
from pathlib import Path
import sys
import zipfile

path, damage, *entries = sys.argv[1:]
with zipfile.ZipFile(path, 'w') as archive:
    for member, source in zip(entries[::2], entries[1::2]):
        method = zipfile.ZIP_STORED if damage == 'bad' and member == entries[-2] else zipfile.ZIP_DEFLATED
        archive.writestr(member, Path(source).read_bytes(), compress_type=method)
    if damage == 'bad':
        last = archive.infolist()[-1]
        offset = last.header_offset + 30 + len(last.filename.encode('ascii'))
if damage == 'bad':
    with open(path, 'r+b') as out:
        out.seek(offset)
        byte = out.read(1)
        out.seek(offset)
        out.write(bytes([byte[0] ^ 1]))
"#,
            &args,
        )?;
        Ok(())
    }

    fn zip_digests(&self, name: &str) -> Fallible<Value> {
        Ok(serde_json::from_slice(&self.python(
            r#"
import hashlib
import json
import sys
import zipfile

with zipfile.ZipFile(sys.argv[1]) as archive:
    print(json.dumps({entry.filename: hashlib.sha256(archive.read(entry)).hexdigest()
                      for entry in archive.infolist() if not entry.is_dir()}))
"#,
            &[name],
        )?)?)
    }

    fn nested_exchange(&self) -> Fallible<String> {
        let xml = document(MANUAL_PATH);
        self.write(PLAIN, xml.as_bytes())?;
        self.pack(
            Path::new(PACKED),
            &[
                (DOCUMENT, xml.as_bytes()),
                (MANUAL_MEMBER, MANUAL),
                (NOTES_MEMBER, NOTES),
            ],
            false,
        )?;
        Ok(xml)
    }

    fn files(&self, name: &str) -> Fallible<BTreeMap<String, Vec<u8>>> {
        fn walk(root: &Path, prefix: &str, files: &mut BTreeMap<String, Vec<u8>>) -> Fallible {
            for entry in fs::read_dir(root)? {
                let entry = entry?;
                let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
                if entry.file_type()?.is_dir() {
                    walk(&entry.path(), &format!("{name}/"), files)?;
                } else {
                    files.insert(name, fs::read(entry.path())?);
                }
            }
            Ok(())
        }
        let mut files = BTreeMap::new();
        walk(&self.0.join(name), "", &mut files)?;
        Ok(files)
    }

    fn no_recovery(&self, output: &str) {
        for name in [
            format!(".regen-stage-{output}"),
            format!(".regen-stage-{output}.copies"),
            format!(".regen-recovery-{output}.json"),
        ] {
            assert!(!self.0.join(&name).exists(), "left {name}");
        }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn document(reference: &str) -> String {
    REQIF.replacen(TEXT, &format!(r#"{TEXT}<xhtml:object data="{reference}" type="application/octet-stream">manual</xhtml:object>"#), 1)
}

fn text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn report(output: Output, exit: i32) -> Fallible<Value> {
    assert_eq!(output.status.code(), Some(exit), "{}", text(&output));
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("{error}: {}", text(&output)).into())
}

fn refuses(output: Output, exit: i32, code: &str) -> Fallible<Value> {
    let value = report(output, exit)?;
    assert!(
        [
            "/diagnostics/0/code",
            "/provider_diagnostics/0/diagnostics/0/code"
        ]
        .into_iter()
        .any(|pointer| value.pointer(pointer) == Some(&json!(code))),
        "expected {code}: {value}"
    );
    assert!(value.get("destinations").is_none(), "{value}");
    Ok(value)
}

fn at<'a>(value: &'a Value, pointer: &str) -> &'a Value {
    value.pointer(pointer).unwrap_or(&Value::Null)
}

fn binding(value: &Value, path: &str, bytes: &[u8]) {
    assert_eq!(at(value, "/destination"), &json!(path), "{value}");
    assert_eq!(
        at(value, "/length"),
        &json!(bytes.len().to_string()),
        "{value}"
    );
    assert_eq!(
        at(value, "/sha256"),
        &json!(regen_core::sha256(bytes)),
        "{value}"
    );
}

fn destinations(value: &Value) -> Fallible<BTreeSet<&str>> {
    at(value, "/destinations")
        .as_array()
        .ok_or("no destinations")?
        .iter()
        .map(|row| {
            at(row, "/relative_path")
                .as_str()
                .ok_or_else(|| "no relative_path".into())
        })
        .collect()
}

#[test]
fn unpacked_conversion_rebases_nested_copies_and_reports_the_installed_bytes() -> Fallible {
    let dir = Directory::new()?;
    dir.nested_exchange()?;
    let primary = "publication/reqs/result.json";
    let manual = "publication/reqs/attachments/manual.bin";
    let notes = "publication/notes/inventory.bin";
    let packed = report(
        dir.convert(PACKED, "packed", &["--destination", primary])?,
        0,
    )?;
    let mut files = dir.files("packed")?;
    let result = files.remove(primary).ok_or("no converted document")?;
    assert_eq!(
        files,
        BTreeMap::from([
            (manual.into(), MANUAL.to_vec()),
            (notes.into(), NOTES.to_vec())
        ])
    );
    let converted: Value = serde_json::from_slice(&result)?;
    let requirement = converted.pointer("/items/LOCK-R01").ok_or("no LOCK-R01")?;
    assert!(
        requirement.to_string().contains(MANUAL_PATH),
        "{requirement}"
    );
    assert_eq!(at(&packed, "/installation/outcome"), &json!("new"));
    assert_eq!(
        destinations(&packed)?,
        BTreeSet::from([primary, manual, notes])
    );
    assert_eq!(at(&packed, "/exchange/source_document"), &json!(DOCUMENT));
    binding(at(&packed, "/exchange/primary"), primary, &result);
    let attachments = at(&packed, "/exchange/attachments")
        .as_array()
        .ok_or("no attachment bindings")?;
    assert_eq!(attachments.len(), 2);
    for (member, path, bytes) in [
        (MANUAL_MEMBER, manual, MANUAL),
        (NOTES_MEMBER, notes, NOTES),
    ] {
        let copy = attachments
            .iter()
            .find(|row| at(row, "/resource").as_str() == Some(member))
            .ok_or(member)?;
        binding(copy, path, bytes);
    }

    // The identical XML as a plain input still treats a missing sibling as an opaque URI.
    let plain = report(dir.convert(PLAIN, "plain", &["--destination", primary])?, 0)?;
    assert!(plain.get("exchange").is_none(), "{plain}");
    assert_eq!(
        dir.files("plain")?,
        BTreeMap::from([(primary.into(), result)])
    );
    let default = report(dir.convert(PACKED, "default", &[])?, 0)?;
    assert_eq!(
        destinations(&default)?,
        BTreeSet::from([
            "deep/result.json",
            "deep/attachments/manual.bin",
            "notes/inventory.bin"
        ])
    );
    refuses(
        dir.convert(PACKED, "too-shallow", &["--destination", "result.json"])?,
        2,
        "reqifz_destination",
    )?;
    assert!(!dir.0.join("too-shallow").exists());
    Ok(())
}

#[test]
fn normalize_packs_deterministically_and_explicit_reqif_unpacks() -> Fallible {
    let dir = Directory::new()?;
    dir.nested_exchange()?;
    let args = [
        "normalize",
        "--format",
        "reqif",
        "--input",
        PACKED,
        "--output",
    ];
    let packed = report(dir.run(&[args.as_slice(), &["first"]].concat())?, 0)?;
    assert_eq!(destinations(&packed)?, BTreeSet::from(["result.reqifz"]));
    assert_eq!(at(&packed, "/exchange/source_document"), &json!(DOCUMENT));
    report(dir.run(&[args.as_slice(), &["second"]].concat())?, 0)?;
    let first = dir.read("first/result.reqifz")?;
    binding(at(&packed, "/exchange/primary"), "result.reqifz", &first);
    assert_eq!(dir.read("second/result.reqifz")?, first);
    report(
        dir.run(&[
            "convert",
            "--from",
            "reqif",
            "--to",
            "reqif",
            "--input",
            PACKED,
            "--output",
            "explicit",
            "--destination",
            "archives/clean.reqifz",
        ])?,
        0,
    )?;
    assert_eq!(dir.read("explicit/archives/clean.reqifz")?, first);

    report(
        dir.run(
            &[
                args.as_slice(),
                &["unpacked", "--destination", "export/deep/clean.reqif"],
            ]
            .concat(),
        )?,
        0,
    )?;
    let xml = dir.read("unpacked/export/deep/clean.reqif")?;
    assert_eq!(
        dir.read("unpacked/export/deep/attachments/manual.bin")?,
        MANUAL
    );
    assert_eq!(dir.read("unpacked/export/notes/inventory.bin")?, NOTES);
    binding(at(&packed, "/exchange/document_member"), DOCUMENT, &xml);
    assert_eq!(
        dir.zip_digests("first/result.reqifz")?,
        json!({
            (DOCUMENT): regen_core::sha256(&xml), (MANUAL_MEMBER): regen_core::sha256(MANUAL),
            (NOTES_MEMBER): regen_core::sha256(NOTES),
        })
    );
    report(dir.convert("first/result.reqifz", "reopened", &[])?, 0)?;
    assert_eq!(dir.read("reopened/deep/attachments/manual.bin")?, MANUAL);
    assert_eq!(dir.read("reopened/notes/inventory.bin")?, NOTES);

    // Packing a plain input writes just its document, even when the referenced file exists.
    fs::create_dir(dir.0.join("attachments"))?;
    dir.write(MANUAL_PATH, MANUAL)?;
    report(
        dir.run(&[
            "convert",
            "--from",
            "reqif",
            "--to",
            "reqif",
            "--input",
            PLAIN,
            "--output",
            "xml-only",
            "--destination",
            "clean.reqifz",
        ])?,
        0,
    )?;
    assert_eq!(
        dir.zip_digests("xml-only/clean.reqifz")?,
        json!({ (PLAIN): regen_core::sha256(&xml) })
    );
    Ok(())
}

#[test]
fn packing_a_plain_document_falls_back_from_a_nonportable_member_name() -> Fallible {
    let dir = Directory::new()?;
    for (input, output) in [
        (".reqif", "no-stem"),
        #[cfg(unix)]
        ("con.reqif", "device"),
    ] {
        dir.write(input, REQIF.as_bytes())?;
        let stated = report(
            dir.run(&[
                "normalize",
                "--format",
                "reqif",
                "--input",
                input,
                "--output",
                output,
                "--destination",
                "bundle.reqifz",
            ])?,
            0,
        )?;
        let digest = at(&stated, "/exchange/document_member/sha256");
        assert!(digest.is_string(), "{stated}");
        assert_eq!(
            dir.zip_digests(&format!("{output}/bundle.reqifz"))?,
            json!({"result.reqif":digest})
        );
    }
    let refusal = refuses(
        dir.run(&[
            "normalize",
            "--format",
            "reqif",
            "--input",
            ".reqif",
            "--output",
            "reserved",
            "--destination",
            "con.reqifz",
        ])?,
        2,
        "target_collision",
    )?;
    assert_eq!(at(&refusal, "/installation"), "not_attempted");
    Ok(())
}

#[test]
fn packed_installation_preserves_a_retained_recovery_journal() -> Fallible {
    let dir = Directory::new()?;
    dir.nested_exchange()?;
    fs::create_dir(dir.0.join("out"))?;
    dir.write("out/result.reqifz", b"previous archive")?;
    let journal = ".regen-recovery-out.json";
    dir.write(journal, b"{}")?;
    for level in ["none", "summary"] {
        let failure = refuses(
            dir.run(&[
                "normalize",
                "--format",
                "reqif",
                "--input",
                PACKED,
                "--output",
                "out",
                "--evidence",
                level,
            ])?,
            8,
            "recovery_required",
        )?;
        assert_eq!(at(&failure, "/diagnostics/0/phase"), "installation");
        assert_eq!(at(&failure, "/next/action"), "needs_operator");
        assert_eq!(
            at(&failure, "/next/command"),
            r#"regen recover --root "." --output "out" --action observe --json"#
        );
        assert_eq!(dir.read(journal)?, b"{}");
        assert_eq!(dir.read("out/result.reqifz")?, b"previous archive");
    }
    Ok(())
}

#[test]
fn output_and_companion_collisions_refuse_without_replacement() -> Fallible {
    let dir = Directory::new()?;
    fs::create_dir(dir.0.join("out"))?;
    dir.write("out/previous.txt", b"keep")?;
    let before = dir.files("out")?;
    for (member, level) in [
        ("RESULT.JSON", "none"),
        ("result.json/notes.bin", "none"),
        ("Regen-Summary.JSON", "summary"),
    ] {
        dir.pack(
            Path::new(PACKED),
            &[("exchange.reqif", REQIF.as_bytes()), (member, NOTES)],
            false,
        )?;
        refuses(
            dir.convert(PACKED, "out", &["--evidence", level])?,
            2,
            "target_collision",
        )?;
        assert_eq!(dir.files("out")?, before);
        dir.no_recovery("out");
    }
    Ok(())
}

#[test]
fn bounded_conversion_refuses_deep_xml_without_installing() -> Fallible {
    let dir = Directory::new()?;
    let depth = usize::try_from(regen_core::contracts::Limits::bounded().depth)?;
    let nested = format!(
        "{}section{}",
        "<xhtml:div>".repeat(depth),
        "</xhtml:div>".repeat(depth)
    );
    let xml = REQIF.replacen(TEXT, &nested, 1);
    dir.pack(
        Path::new(PACKED),
        &[("exchange.reqif", xml.as_bytes()), (MANUAL_PATH, MANUAL)],
        false,
    )?;
    let refused = report(dir.convert(PACKED, "out", &["--capacity", "bounded"])?, 5)?;
    assert_eq!(at(&refused, "/disposition"), &json!("limit_exceeded"));
    let diagnostic = at(&refused, "/diagnostics/0/message")
        .as_str()
        .ok_or("no diagnostic")?;
    for part in ["Limit depth", "needed", "allowed", "reduce the nesting"] {
        assert!(diagnostic.contains(part), "{diagnostic}");
    }
    assert!(!dir.0.join("out").exists());
    dir.no_recovery("out");
    Ok(())
}

#[test]
fn late_attachment_crc_failure_preserves_the_entire_previous_output() -> Fallible {
    let dir = Directory::new()?;
    let xml = document(MANUAL_PATH);
    dir.pack(
        Path::new(PACKED),
        &[
            ("exchange.reqif", xml.as_bytes()),
            (MANUAL_PATH, MANUAL),
            ("attachments/z-notes.bin", NOTES),
        ],
        true,
    )?;
    fs::create_dir_all(dir.0.join("out/attachments"))?;
    dir.write("out/result.json", b"previous result")?;
    dir.write("out/attachments/manual.bin", b"previous manual")?;
    dir.write("out/result.reqifz", b"previous archive")?;
    let before = dir.files("out")?;
    for options in [
        &[
            "convert",
            "--from",
            "reqif",
            "--to",
            "json",
            "--evidence",
            "none",
        ][..],
        &[
            "convert",
            "--from",
            "reqif",
            "--to",
            "json",
            "--evidence",
            "summary",
        ],
        &["normalize", "--format", "reqif", "--evidence", "none"],
    ] {
        let failed = refuses(
            dir.run(&[options, &["--input", PACKED, "--output", "out"]].concat())?,
            2,
            "reqifz_archive",
        )?;
        let diagnostic = failed.to_string();
        assert!(
            diagnostic.contains("z-notes.bin") && diagnostic.contains("CRC"),
            "{diagnostic}"
        );
        assert_eq!(dir.files("out")?, before);
        dir.no_recovery("out");
    }
    Ok(())
}

#[test]
fn measure_and_trace_use_the_reqif_document_not_its_container() -> Fallible {
    let dir = Directory::new()?;
    let xml = dir.nested_exchange()?;
    let run = |operation, input, extra: &[&str]| {
        let args = [
            operation,
            "--from",
            "reqif",
            "--to",
            "json",
            "--input",
            input,
            "--evidence",
            "none",
        ];
        report(dir.run(&[args.as_slice(), extra].concat())?, 0)
    };
    let measure = |input, output| -> Fallible<Value> {
        run("measure", input, &["--output", output])?;
        let mut files = dir.files(output)?;
        let metrics = files
            .remove("regen-metrics.json")
            .ok_or("no installed metrics")?;
        assert!(
            files.is_empty(),
            "measure installed extra files: {:?}",
            files.keys()
        );
        Ok(serde_json::from_slice(&metrics)?)
    };
    let packed = measure(PACKED, "packed-measure")?;
    let plain = measure(PLAIN, "plain-measure")?;
    assert_eq!(at(&packed, "/disposition"), &json!("completed"));
    let digest = at(&plain, "/output/sha256")
        .as_str()
        .ok_or("no measured output digest")?;
    assert_eq!(at(&packed, "/output/sha256").as_str(), Some(digest));
    let metrics = at(&packed, "/metrics").as_array().ok_or("no metrics")?;
    let metric = |id| {
        metrics
            .iter()
            .find(|metric| at(metric, "/id").as_str() == Some(id))
            .ok_or(id)
    };
    assert_eq!(
        at(metric("size.source_bytes")?, "/value"),
        &json!(xml.len())
    );
    let coverage = metric("coverage.typed_values")?;
    assert!(
        at(coverage, "/value")
            .as_u64()
            .is_some_and(|count| count > 0),
        "{coverage}"
    );

    let packed = run("trace", PACKED, &[])?;
    let plain = run("trace", PLAIN, &[])?;
    assert_eq!(at(&packed, "/format"), &json!("regen.element-trace/2"));
    fn source_elements(trace: &Value) -> Fallible<&[Value]> {
        let source = at(trace, "/layers")
            .as_array()
            .ok_or("no trace layers")?
            .iter()
            .find(|layer| at(layer, "/artifact/profile").as_str() == Some(REQIF_PROFILE))
            .ok_or("no ReqIF layer")?;
        at(source, "/elements")
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| "no source elements".into())
    }
    let packed = source_elements(&packed)?;
    assert_eq!(packed, source_elements(&plain)?);
    assert!(
        packed.iter().any(|element| {
            at(element, "/address")
                .as_str()
                .is_some_and(|address| address.starts_with("/items/LOCK-R01"))
                && at(element, "/span").is_object()
        }),
        "trace does not locate LOCK-R01 in the ReqIF document"
    );
    Ok(())
}

#[test]
fn packed_pairs_cases_and_chains_bind_the_xml_on_cli_and_mcp() -> Fallible {
    const CANDIDATE: &str = "packed/result.reqifz";
    let dir = Directory::new()?;
    let xml = dir.nested_exchange()?;
    let normalized = report(
        dir.run(&[
            "normalize",
            "--format",
            "reqif",
            "--input",
            PACKED,
            "--output",
            "packed",
        ])?,
        0,
    )?;
    let digest = at(&normalized, "/exchange/document_member/sha256");
    assert!(digest.is_string(), "{normalized}");
    let reqif_pair = [
        "--from",
        "reqif",
        "--to",
        "reqif",
        "--input",
        PACKED,
        "--candidate",
        CANDIDATE,
    ];
    let run = |operation, options: &[&str]| {
        report(
            dir.run(&[&[operation, "--evidence", "none"], options].concat())?,
            0,
        )
    };
    let product = |path| -> Fallible<Value> { Ok(serde_json::from_slice(&dir.read(path)?)?) };
    run(
        "measure",
        &[&reqif_pair[..], &["--output", "pair"]].concat(),
    )?;
    let pair = product("pair/regen-metrics.json")?;
    assert_eq!(at(&pair, "/disposition"), "completed");
    assert_eq!(
        at(&pair, "/inputs/0/sha256"),
        &json!(regen_core::sha256(xml.as_bytes()))
    );
    assert_eq!(at(&pair, "/output/sha256"), digest);
    let trace = run("trace", &reqif_pair)?;
    assert_eq!(at(&trace, "/layers/1/artifact/sha256"), digest);

    dir.write(
        "cases.json",
        &serde_json::to_vec(&json!({
            "format":"regen.measure-cases/2", "title":"Packed pairs",
            "cases":[{"id":"paired","input":PACKED,"candidate":CANDIDATE,
                      "reference":CANDIDATE,"inverse_candidate":PACKED}]
        }))?,
    )?;
    run(
        "measure",
        &[
            "--from",
            "reqif",
            "--to",
            "reqif",
            "--cases",
            "cases.json",
            "--output",
            "set",
        ],
    )?;
    let set = product("set/regen-metrics-set.json")?;
    assert_eq!(at(&set, "/population/completed"), 1);
    assert_eq!(at(&set, "/population/missing"), 0);
    let member = product("set/members/paired.metrics.json")?;
    assert_eq!(at(&member, "/output/sha256"), digest);
    fn restored(record: &Value) -> Fallible {
        let metric = at(record, "/metrics")
            .as_array()
            .and_then(|rows| {
                rows.iter()
                    .find(|row| at(row, "/id") == "roundtrip.source_restored")
            })
            .ok_or("missing reconstruction comparison")?;
        assert_eq!(at(metric, "/state"), "pass", "{metric}");
        Ok(())
    }
    restored(&member)?;

    // The target profile, not the filename or source profile, selects the transport.
    const JSON: &str = "plain-json.reqifz";
    report(dir.convert(PLAIN, "json", &[])?, 0)?;
    let json_bytes = dir.read("json/result.json")?;
    dir.write(JSON, &json_bytes)?;
    run(
        "measure",
        &[
            "--from",
            "reqif",
            "--to",
            "json",
            "--input",
            PACKED,
            "--candidate",
            JSON,
            "--reference",
            JSON,
            "--inverse-candidate",
            PACKED,
            "--output",
            "mixed",
        ],
    )?;
    let mixed = product("mixed/regen-metrics.json")?;
    assert_eq!(
        at(&mixed, "/output/sha256"),
        &json!(regen_core::sha256(&json_bytes))
    );
    restored(&mixed)?;

    dir.write(
        "steps.json",
        &serde_json::to_vec(&json!({
            "format":"regen.trace-steps/1",
            "steps":[{"from":"reqif","to":"reqif","input":PACKED,"candidate":CANDIDATE},
                     {"from":"reqif","to":"json","input":CANDIDATE,"candidate":JSON}]
        }))?,
    )?;
    let chain = run("trace", &["--steps", "steps.json"])?;
    assert_eq!(at(&chain, "/layers/1/artifact/sha256"), digest);
    assert_eq!(
        at(&chain, "/layers/2/artifact/sha256"),
        at(&mixed, "/output/sha256")
    );

    #[cfg(feature = "mcp")]
    {
        const FULL_LIMIT: u64 = 1 << 20;
        let file = |path| json!({"file":path});
        let source = json!({"file":PACKED,"sha256":regen_core::sha256(&dir.read(PACKED)?)});
        let candidate =
            json!({"file":CANDIDATE,"sha256":regen_core::sha256(&dir.read(CANDIDATE)?)});
        let packed_pair = json!({
            "from":"reqif","to":"reqif","source":source,"candidate":candidate,
            "detail":"full","max_result_bytes":FULL_LIMIT
        });
        let replies = mcp(
            &dir,
            &[
                ("regen_measure", packed_pair.clone()),
                (
                    "regen_measure",
                    json!({
                        "from":"reqif","to":"json","source":source,"candidate":file(JSON),
                        "reference":file(JSON),"inverse_candidate":source,
                        "detail":"full","max_result_bytes":FULL_LIMIT
                    }),
                ),
                (
                    "regen_measure_set",
                    json!({
                        "from":"reqif","to":"reqif","title":"Packed pairs",
                        "detail":"full","max_result_bytes":FULL_LIMIT,
                        "cases":[{"id":"paired","source":source,"candidate":candidate,
                                  "reference":candidate,"inverse_candidate":source}]
                    }),
                ),
                ("regen_trace", packed_pair),
                (
                    "regen_trace",
                    json!({"detail":"full","max_result_bytes":FULL_LIMIT,"steps":[
                        {"from":"reqif","to":"reqif","source":source,"candidate":candidate},
                        {"from":"reqif","to":"json","source":candidate,"candidate":file(JSON)}
                    ]}),
                ),
                (
                    "regen_convert",
                    json!({"from":"reqif","to":"json","source":source}),
                ),
            ],
        )?;
        let [
            (false, served_pair),
            (false, served_mixed),
            (false, served_set),
            (false, served_trace),
            (false, served_chain),
            (true, refusal),
        ] = replies.as_slice()
        else {
            let errors: Vec<_> = replies
                .iter()
                .enumerate()
                .filter_map(|(i, (error, reply))| error.then_some((i, at(reply, "/diagnostics"))))
                .collect();
            return Err(format!("unexpected MCP outcomes: {errors:?}").into());
        };
        assert_eq!(served_pair, &pair);
        assert_eq!(served_mixed, &mixed);
        assert_eq!(at(served_set, "/metrics_set"), &set);
        assert_eq!(at(served_set, "/members/0/metrics"), &member);
        assert_eq!(served_trace, &trace);
        assert_eq!(served_chain, &chain);
        assert_eq!(at(refusal, "/diagnostics/0/code"), "reqifz_use_cli");
        assert_eq!(at(refusal, "/next/action"), "use_cli");
        assert!(
            at(refusal, "/diagnostics/0/message")
                .as_str()
                .is_some_and(|s| s.contains(".reqifz archive"))
        );
    }
    Ok(())
}

#[cfg(feature = "mcp")]
fn mcp(dir: &Directory, calls: &[(&str, Value)]) -> Fallible<Vec<(bool, Value)>> {
    use std::{
        io::{BufRead, BufReader, Write},
        process::Stdio,
    };

    let mut child = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&dir.0)
        .env_remove("REGEN_EVIDENCE")
        .args(["mcp", "--root"])
        .arg(&dir.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("missing MCP stdin")?;
    let mut lines = BufReader::new(child.stdout.take().ok_or("missing MCP stdout")?).lines();
    let mut send = |message: Value| -> Fallible {
        serde_json::to_writer(&mut stdin, &message)?;
        writeln!(stdin)?;
        stdin.flush()?;
        Ok(())
    };
    let mut read = || -> Fallible<Value> {
        Ok(serde_json::from_str(
            &lines.next().ok_or("missing MCP reply")??,
        )?)
    };
    let replies = (|| {
        send(
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{
                "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"reqifz-tests","version":"0"}
            }}),
        )?;
        let initialized = read()?;
        if at(&initialized, "/result/protocolVersion") != "2025-11-25" {
            return Err(format!("MCP initialization failed: {initialized}").into());
        }
        send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        calls
            .iter()
            .enumerate()
            .map(|(index, (name, arguments))| {
                send(
                    json!({"jsonrpc":"2.0","id":index+1,"method":"tools/call","params":{
                        "name":name,"arguments":arguments
                    }}),
                )?;
                let reply = read()?;
                let error = at(&reply, "/result/isError")
                    .as_bool()
                    .ok_or_else(|| format!("{name}: {reply}"))?;
                let document = at(&reply, "/result/content/0/text")
                    .as_str()
                    .ok_or_else(|| format!("{name}: {reply}"))?;
                Ok((error, serde_json::from_str(document)?))
            })
            .collect()
    })();
    drop(stdin);
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("MCP exited with {status}").into());
    }
    replies
}

#[test]
fn summary_counts_reqif_units_and_installs_copies() -> Fallible {
    let dir = Directory::new()?;
    dir.nested_exchange()?;
    let mut summaries = Vec::new();
    for (input, output) in [(PLAIN, "plain"), (PACKED, "packed")] {
        let stated = report(
            dir.convert(
                input,
                output,
                &[
                    "--evidence",
                    "summary",
                    "--destination",
                    "release/deep/result.json",
                ],
            )?,
            0,
        )?;
        let path = format!("{output}/regen-summary.json");
        let bytes = dir.read(&path)?;
        assert_eq!(
            at(&stated, "/evidence/companion"),
            &json!({"path":path,"bytes":bytes.len(),"sha256":regen_core::sha256(&bytes)})
        );
        let summary: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(at(&summary, "/format"), &json!("regen.run-summary/2"));
        summaries.push(summary);
    }
    let [plain, packed] = summaries.as_slice() else {
        return Err("expected both summaries".into());
    };
    assert_eq!(
        at(packed, "/counts/typed_values"),
        at(plain, "/counts/typed_values")
    );
    assert!(
        at(packed, "/counts/typed_values/denominator")
            .as_u64()
            .is_some_and(|count| count > 0)
    );
    assert_eq!(
        dir.read("packed/release/deep/attachments/manual.bin")?,
        MANUAL
    );
    assert_eq!(dir.read("packed/release/notes/inventory.bin")?, NOTES);
    Ok(())
}

#[cfg(feature = "evidence-zip")]
#[test]
fn complete_record_binds_the_result_and_keeps_copies_out_of_the_unit_table() -> Fallible {
    use regen_core::evidence::read::Archive;

    let dir = Directory::new()?;
    dir.nested_exchange()?;
    let mut tables = Vec::new();
    for (input, output) in [(PLAIN, "plain"), (PACKED, "packed")] {
        let stated = report(
            dir.convert(
                input,
                output,
                &[
                    "--evidence",
                    "complete",
                    "--destination",
                    "release/deep/result.json",
                ],
            )?,
            0,
        )?;
        let path = format!("{output}/regen-evidence.zip");
        let bytes = dir.read(&path)?;
        assert_eq!(
            at(&stated, "/evidence/companion"),
            &json!({"path":path,"bytes":bytes.len(),"sha256":regen_core::sha256(&bytes)})
        );
        let mut archive = Archive::open(std::io::Cursor::new(bytes))?;
        let mut manifest = Vec::new();
        archive.read("manifest.json", &mut manifest)?;
        let manifest: Value = serde_json::from_slice(&manifest)?;
        let digest = regen_core::sha256(&dir.read(&format!("{output}/release/deep/result.json"))?);
        assert!(
            at(&manifest, "/outputs")
                .as_array()
                .ok_or("no record outputs")?
                .iter()
                .any(|row| at(row, "/role").as_str() == Some("primary")
                    && at(row, "/sha256").as_str() == Some(&digest)),
            "{manifest}"
        );
        let mut units = Vec::new();
        archive.expand("format-source-units.json", &mut units)?;
        tables.push(units);
    }
    let [plain, packed] = tables.as_slice() else {
        return Err("expected both unit tables".into());
    };
    let rows: Vec<Value> = serde_json::from_slice(packed)?;
    let xml_digest = regen_core::sha256(&dir.read(PLAIN)?);
    assert!(
        rows.iter()
            .any(|row| row.pointer("/span/sha256").and_then(Value::as_str) == Some(&xml_digest))
    );
    assert_eq!(packed, plain);
    assert_eq!(
        dir.read("packed/release/deep/attachments/manual.bin")?,
        MANUAL
    );
    assert_eq!(dir.read("packed/release/notes/inventory.bin")?, NOTES);
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires REGEN_REQIFZ_TINY_FS naming an isolated 64–256 KiB filesystem"]
fn disk_refusal_preserves_the_entire_previous_output() -> Fallible {
    let path = PathBuf::from(
        std::env::var_os("REGEN_REQIFZ_TINY_FS")
            .ok_or("set REGEN_REQIFZ_TINY_FS to a dedicated tiny filesystem")?,
    );
    let disk = Directory::under(&path)?;
    let scratch = Directory::new()?;
    fs::create_dir(disk.0.join("out"))?;
    disk.write("out/result.json", b"keep the former result")?;
    let before = disk.files("out")?;
    let available: usize = serde_json::from_slice(&disk.python(
        "import os; s = os.statvfs('.'); print(s.f_bavail * s.f_frsize)",
        &[],
    )?)?;
    assert!(
        (32 * 1024..=256 * 1024).contains(&available),
        "expected a small isolated filesystem, got {available} bytes free"
    );
    // The source archive occupies only a few blocks; the ordinary attachment does not fit unpacked.
    let page = b"Binding, pages and labels for the printed manual.\n";
    let manual = page.repeat(available.div_ceil(page.len()) + 1);
    scratch.pack(
        &disk.0.join(PACKED),
        &[("exchange.reqif", REQIF.as_bytes()), (MANUAL_PATH, &manual)],
        false,
    )?;
    let failed = refuses(disk.convert(PACKED, "out", &[])?, 5, "output_disk_space")?;
    assert_eq!(at(&failed, "/diagnostics/0/phase"), "installation");
    let message = failed.to_string();
    let quantity = regex::Regex::new(r"needed (\d+) bytes, available (\d+) bytes")?;
    let (_, [needed, available]) = quantity
        .captures(&message)
        .ok_or_else(|| format!("no disk quantities: {message}"))?
        .extract();
    assert_eq!(needed.parse::<usize>()?, manual.len());
    assert!(available.parse::<usize>()? < manual.len(), "{message}");
    assert!(message.contains("free space or quota"), "{message}");
    assert_eq!(disk.files("out")?, before);
    disk.no_recovery("out");
    Ok(())
}

#[test]
fn roundtrip_refuses_packed_input_before_xml_parsing() -> Fallible {
    let directory = Directory::new()?;
    directory.nested_exchange()?;
    refuses(
        directory.run(&[
            "roundtrip",
            "--from",
            "reqif",
            "--via",
            "json",
            "--input",
            PACKED,
            "--output",
            "out",
        ])?,
        3,
        "chain_packed",
    )?;
    Ok(())
}
