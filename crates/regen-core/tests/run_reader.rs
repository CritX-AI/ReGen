// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "evidence-zip")]
use regen_core::evidence::read::Archive;
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
const PIN: &[u8] = include_bytes!("../contracts/fixtures/run/s.zip");
type Test = Result<(), Box<dyn std::error::Error>>;
struct Clean(PathBuf);
impl Clean {
    fn new() -> std::io::Result<Self> {
        static ID: AtomicU64 = AtomicU64::new(0);
        let temp = std::env::temp_dir().join(format!(
            "regen-reader-test-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&temp)?;
        // Only this account may change entries in it, whatever the umask.
        #[cfg(unix)]
        fs::set_permissions(&temp, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        Ok(Self(temp))
    }
}
impl Drop for Clean {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn pinned_snapshot_raw_expanded_and_unpacked() -> Test {
    let clean = Clean::new()?;
    let temp = clean.0.clone();
    let mut archive = Archive::open(Cursor::new(PIN))?;
    let mut zip = zip::ZipArchive::new(Cursor::new(PIN))?;
    let dest = temp.join("unpacked");
    // Extraction is asserted where it is supported; elsewhere unpack refuses and creates nothing.
    let supported = cfg!(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple"
    ));
    let unpacked = archive.unpack(&dest);
    if supported {
        unpacked?;
        assert!(archive.unpack(&dest).is_err());
    } else {
        let refused = unpacked
            .err()
            .ok_or("unpack is not available on this target")?;
        assert_eq!(refused.code, "unpack_unavailable");
        assert!(!dest.exists());
    }
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name()?.into_owned();
        let mut expected = Vec::new();
        entry.read_to_end(&mut expected)?;
        let mut got = Vec::new();
        archive.read(&name, &mut got)?;
        assert_eq!(got, expected);
        if supported {
            assert_eq!(fs::read(dest.join(&name))?, got);
        }
    }
    let mut out = Vec::new();
    assert!(archive.read("RUN.JSON", &mut out).is_err());
    assert!(archive.expand("run.json", &mut out).is_err());
    assert_eq!(out.len(), 0);
    for (name, expected) in [
        ("format-dispositions.json", 62),
        ("format-provenance.json", 72),
        ("format-output-units.json", 72),
    ] {
        out.clear();
        archive.expand(name, &mut out)?;
        let v: serde_json::Value = serde_json::from_slice(&out)?;
        let a = v
            .as_array()
            .or_else(|| v.get("edges").and_then(serde_json::Value::as_array))
            .ok_or("not an expanded array")?;
        assert_eq!(a.len(), expected);
        if name == "format-dispositions.json" {
            let mut units = Vec::new();
            archive.expand("format-source-units.json", &mut units)?;
            let units: Vec<serde_json::Value> = serde_json::from_slice(&units)?;
            assert_eq!(
                a.iter().map(|r| &r["unit"]).collect::<Vec<_>>(),
                units.iter().collect::<Vec<_>>()
            );
        }
    }
    let listed = serde_json::to_value(archive.members())?;
    assert_eq!(
        listed.pointer("/0"),
        Some(
            &serde_json::json!({"bytes":archive.members().first().map_or(0, |m| m.bytes),
            "path":"manifest.json","role":"manifest",
            "sha256":archive.members().first().map(|m| m.sha256.clone()),"stage":"main"})
        )
    );
    Ok(())
}

/// The path to the destination's parent is the caller's: a link in it is followed. A link as
/// the destination name is refused with what to do instead, and an existing name is kept.
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
#[test]
fn unpack_follows_the_named_parent_but_not_a_linked_destination() -> Test {
    let clean = Clean::new()?;
    let real = clean.0.join("real");
    fs::create_dir(&real)?;
    fs::set_permissions(&real, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    let through = clean.0.join("through");
    std::os::unix::fs::symlink(&real, &through)?;
    let mut archive = Archive::open(Cursor::new(PIN))?;
    archive.unpack(&through.join("record"))?;
    assert_eq!(fs::read(real.join("record/run.json"))?.len() as u64, {
        let mut run = Vec::new();
        archive.read("run.json", &mut run)?;
        run.len() as u64
    });
    let target = clean.0.join("target");
    fs::create_dir(&target)?;
    let linked = clean.0.join("linked");
    std::os::unix::fs::symlink(&target, &linked)?;
    let e = archive
        .unpack(&linked)
        .err()
        .ok_or("followed a linked name")?;
    assert!(e.message.contains("symbolic link"), "{}", e.message);
    assert!(e.message.contains("name a new directory"), "{}", e.message);
    assert_eq!(fs::read_dir(&target)?.count(), 0);
    let dangling = clean.0.join("dangling");
    std::os::unix::fs::symlink(clean.0.join("absent"), &dangling)?;
    assert!(archive.unpack(&dangling).is_err());
    assert!(!clean.0.join("absent").exists());
    let e = archive
        .unpack(&real.join("record"))
        .err()
        .ok_or("replaced an existing directory")?;
    assert!(e.message.contains("choose a new destination directory"));
    // Nothing but the published record is left beside it.
    let names: Vec<_> = fs::read_dir(&real)?
        .map(|e| e.map(|e| e.file_name()))
        .collect::<Result<_, _>>()?;
    assert_eq!(names, ["record"]);
    Ok(())
}

/// The spool holds the bytes checked at open under no name: nothing is left if the process dies.
#[cfg(unix)]
#[test]
fn the_private_spool_has_no_name() -> Test {
    let prefix = format!(".regen-record-{}-", std::process::id());
    let named = || -> std::io::Result<usize> {
        Ok(fs::read_dir(std::env::temp_dir())?
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
            .count())
    };
    let before = named()?;
    let mut archive = Archive::open(Cursor::new(PIN))?;
    let mut expanded = Vec::new();
    archive.expand("format-provenance.json", &mut expanded)?;
    assert_eq!(named()?, before);
    assert!(expanded.starts_with(b"{\""));
    Ok(())
}

fn field<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], Box<dyn std::error::Error>> {
    Ok(bytes.get(at..at + N).ok_or("short archive")?.try_into()?)
}
fn number(bytes: &[u8], at: usize, width: usize) -> Result<usize, Box<dyn std::error::Error>> {
    Ok(match width {
        2 => usize::from(u16::from_le_bytes(field(bytes, at)?)),
        _ => usize::try_from(u32::from_le_bytes(field(bytes, at)?))?,
    })
}
fn put(bytes: &mut [u8], at: usize, value: usize) -> Test {
    bytes
        .get_mut(at..at + 4)
        .ok_or("short header")?
        .copy_from_slice(&u32::try_from(value)?.to_le_bytes());
    Ok(())
}
/// Lay the archive out again with one member's compressed stream changed, keeping every
/// header, offset and directory extent consistent with the changed stream.
fn relay(
    zip: &[u8],
    target: usize,
    change: impl Fn(&mut Vec<u8>),
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let end = zip.len() - 22;
    let count = number(zip, end + 10, 2)?;
    let mut cd = number(zip, end + 16, 4)?;
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for i in 0..count {
        let n = number(zip, cd + 28, 2)?;
        let packed = number(zip, cd + 20, 4)?;
        let local = number(zip, cd + 42, 4)?;
        let mut header = zip.get(cd..cd + 46 + n).ok_or("central")?.to_vec();
        let mut entry = zip.get(local..local + 30 + n).ok_or("local")?.to_vec();
        let mut data = zip
            .get(local + 30 + n..local + 30 + n + packed)
            .ok_or("data")?
            .to_vec();
        if i == target {
            change(&mut data);
        }
        put(&mut entry, 18, data.len())?;
        put(&mut header, 20, data.len())?;
        put(&mut header, 42, out.len())?;
        out.extend(entry);
        out.extend(data);
        central.extend(header);
        cd += 46 + n;
    }
    let start = out.len();
    out.extend(&central);
    let mut eocd = zip.get(end..).ok_or("end")?.to_vec();
    put(&mut eocd, 12, central.len())?;
    put(&mut eocd, 16, start)?;
    out.extend(eocd);
    Ok(out)
}
/// A stream that ends early, or one followed by surplus bytes, inside extents that agree.
#[test]
fn streams_are_checked_inside_consistent_extents() -> Test {
    let same = relay(PIN, 1, |_| ())?;
    assert_eq!(same, PIN);
    let refused = |bytes: Vec<u8>| -> Result<String, Box<dyn std::error::Error>> {
        Ok(Archive::open(Cursor::new(bytes))
            .err()
            .ok_or("accepted an altered stream")?
            .message)
    };
    for cut in [1, 2, 64] {
        let truncated = relay(PIN, 1, |d| d.truncate(d.len() - cut))?;
        assert_eq!(refused(truncated)?, "truncated DEFLATE stream");
    }
    let surplus = relay(PIN, 1, |d| d.push(0))?;
    assert_eq!(
        refused(surplus)?,
        "surplus compressed data after the end of the stream"
    );
    let central = number(PIN, PIN.len() - 6, 4)?;
    let mut moved = PIN.to_vec();
    let n = number(PIN, central + 28, 2)?;
    put(&mut moved, central + 46 + n + 42, 1)?;
    assert_eq!(
        refused(moved)?,
        "central offset differs from the end of the previous local entry"
    );
    Ok(())
}

/// The contract's sections, with the builders' reasons that each covers: the ZIP profile,
/// member names, limits, the control documents (manifest, run, stages, roles and checks) and
/// the compact rows.
const CONTRACT: &[(&str, &[&str])] = &[
    (
        "zip",
        &[
            "central version",
            "local header mismatch",
            "central flags",
            "central timestamp",
            "stream CRC",
            "local name mismatch",
            "DEFLATE extent",
            "malformed DEFLATE",
            "ZIP64",
            "central extra or comment",
            "multiple disks",
            "entry attributes",
            "local order or offset",
            "central header",
            "raw entry count",
            "entry extents",
            "central directory extent",
            "archive comment",
            "end record not at EOF",
            "method is not DEFLATE",
            "manifest not first",
        ],
    ),
    ("limit", &["expanded byte limit", "archive byte limit"]),
    (
        "names",
        &["duplicate name", "nonportable path", "path collision"],
    ),
    (
        "controls",
        &[
            "member digest",
            "missing member",
            "extra member",
            "unknown control field",
            "selected checks differ",
            "wrong order",
            "format roles",
            "duplicate control field",
            "noncanonical control",
            "archive member order",
            "schema constant",
            "schema enum",
            "forbidden field",
            "string pattern",
            "noncanonical option",
            "option order or duplicate",
            "effective options",
            "selection mismatch",
            "binding mismatch",
            "schema alternative",
            "member length",
            "stage prefix",
            "run role",
            "missing control field",
            "retained member binding",
            "unbound checker",
            "bad pointer",
            "repeated observation name",
            "reserved serde key",
            "native result",
            "observation stage",
            "producer identity",
            "unknown operation",
            "array length",
            "string length",
        ],
    ),
    (
        "rows",
        &[
            "disposition population",
            "target index",
            "disposition reason",
            "unit span",
            "edge owner",
            "edge source index",
            "edge dictionary index",
            "edge span",
        ],
    ),
];
/// The reader's wording of each builder reason: a refusal must name its case's reason, not only
/// its section. Where the builders' altered length or offset is met first at the next entry, the
/// reader names that entry's offset.
const REASONS: &[(&str, &[&str])] = &[
    ("central version", &["central version"]),
    ("local header mismatch", &["local header mismatch"]),
    ("central flags", &["central flags"]),
    ("central timestamp", &["central timestamp"]),
    ("stream CRC", &["stream CRC"]),
    ("local name mismatch", &["local name mismatch"]),
    (
        "DEFLATE extent",
        &[
            "DEFLATE extent",
            "stream longer than its declared length",
            "central offset differs from the end of the previous local entry",
        ],
    ),
    ("malformed DEFLATE", &["malformed DEFLATE"]),
    ("ZIP64", &["ZIP64"]),
    ("central extra or comment", &["central extra or comment"]),
    ("multiple disks", &["multiple disks"]),
    ("entry attributes", &["entry attributes"]),
    (
        "local order or offset",
        &[
            "central offset differs from the end of the previous local entry",
            "local header signature",
        ],
    ),
    ("central header", &["central header"]),
    ("raw entry count", &["raw entry count"]),
    ("entry extents", &["entry extents"]),
    ("central directory extent", &["central directory extent"]),
    ("archive comment", &["archive comment"]),
    ("end record not at EOF", &["end record not at EOF"]),
    ("method is not DEFLATE", &["method is not DEFLATE"]),
    ("manifest not first", &["manifest not first"]),
    ("expanded byte limit", &["complete/expanded needs at least"]),
    ("archive byte limit", &["complete/archive needs at least"]),
    ("duplicate name", &["duplicate name"]),
    ("nonportable path", &["nonportable path"]),
    ("path collision", &["path collision"]),
    ("member digest", &["member digest"]),
    ("missing member", &["missing member"]),
    ("extra member", &["extra member"]),
    ("member length", &["member length"]),
    ("archive member order", &["archive member order"]),
    ("unknown control field", &["unknown field `"]),
    ("duplicate control field", &["duplicate field `"]),
    (
        "missing control field",
        &[
            "missing field `",
            "supply the resolved, nonempty operation slots",
        ],
    ),
    ("noncanonical control", &["noncanonical control"]),
    (
        "schema constant",
        &[
            "manifest tag or level mismatch",
            "an executed check requires a native observation",
        ],
    ),
    (
        "schema enum",
        &[
            "selection origin outside its values",
            "check outcome outside its values",
        ],
    ),
    (
        "schema alternative",
        &[
            "check pointer is not an RFC 6901 JSON pointer",
            "check observation is not a native observation in its stage",
        ],
    ),
    (
        "forbidden field",
        &["unknown option name for this operation"],
    ),
    (
        "string pattern",
        &[
            "unknown option name for this operation",
            "supply a nonempty member role",
            "member stage outside the stage grammar",
            "supply a portable regular-file member path",
            "check stage outside the stage grammar",
        ],
    ),
    (
        "string length",
        &["supply the resolved, nonempty operation slots"],
    ),
    (
        "array length",
        &["omit empty options and order the rest by unique name"],
    ),
    (
        "wrong order",
        &[
            "supply members in unique (stage,path) order",
            "order each binding list by unique (role,key)",
            "supply one ordered check for every selection",
        ],
    ),
    (
        "stage prefix",
        &[
            "prefix the member path with its complete stage",
            "root payload claims a stage-qualified path",
        ],
    ),
    (
        "run role",
        &[
            "declare exactly one main/run.json",
            "missing run member",
            "use the required native path for the member role",
        ],
    ),
    ("selection mismatch", &["run and manifest operation differ"]),
    ("unknown operation", &["supply the capability operation"]),
    ("noncanonical option", &["noncanonical option value"]),
    (
        "option order or duplicate",
        &["omit empty options and order the rest by unique name"],
    ),
    (
        "effective options",
        &[
            "unknown option name for this operation",
            "file option requires a binding identity",
        ],
    ),
    (
        "binding mismatch",
        &["manifest file identity differs from run binding"],
    ),
    (
        "selected checks differ",
        &[
            "supply one ordered check for every selection",
            "check differs from its selection",
        ],
    ),
    ("unbound checker", &["unbound checker"]),
    ("bad pointer", &["bad pointer into native observation"]),
    (
        "repeated observation name",
        &["repeated object name in a followed native observation"],
    ),
    ("reserved serde key", &["uses the reserved serde key"]),
    ("native result", &["native result"]),
    (
        "observation stage",
        &["check observation is not a native observation in its stage"],
    ),
    (
        "format roles",
        &["completed conversion needs one inventory"],
    ),
    (
        "retained member binding",
        &["differs from its stage's binding"],
    ),
    ("producer identity", &["producer identity"]),
    ("disposition population", &["disposition population"]),
    ("target index", &["target index"]),
    (
        "disposition reason",
        &["disposition reason", "disposition row: invalid value"],
    ),
    ("unit span", &["a unit row lies outside its artifact"]),
    ("edge owner", &["edge owner"]),
    ("edge source index", &["edge source index"]),
    (
        "edge dictionary index",
        &[
            "edge dictionary index",
            "provenance edge row: invalid value",
        ],
    ),
    ("edge span", &["edge span"]),
];
/// The section a builder's reason belongs to.
fn section_of_reason(reason: &str) -> Option<&'static str> {
    CONTRACT
        .iter()
        .find(|(_, reasons)| reasons.contains(&reason))
        .map(|(section, _)| *section)
}
/// The section a refusal belongs to, from its code and what it names, independently of the
/// builders' wording.
fn section_of_refusal(e: &regen_core::Error) -> &'static str {
    let names = ["nonportable path", "path collision", "duplicate name"];
    let zip = [
        "central",
        "local header",
        "local name",
        "DEFLATE",
        "stream",
        "ZIP64",
        "disks",
        "entry attributes",
        "entry extents",
        "archive comment",
        "end record",
        "manifest not first",
        "raw entry count",
        "ZIP header",
        "surplus compressed",
        "directory extent",
    ];
    match e.code {
        "limit_exceeded" => "limit",
        "compact_record" => "rows",
        _ if names.iter().any(|n| e.message.contains(n)) => "names",
        _ if zip.iter().any(|n| e.message.contains(n)) => "zip",
        _ => "controls",
    }
}
/// An archive that only reports its length: the length ceiling is checked before any byte is
/// read, so no file of that size is needed.
struct Length(u64, u64);
impl Read for Length {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        buf.fill(0);
        let n = (buf.len() as u64).min(self.0.saturating_sub(self.1));
        self.1 += n;
        Ok(usize::try_from(n).unwrap_or_default())
    }
}
impl std::io::Seek for Length {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.1 = match to {
            std::io::SeekFrom::Start(n) => n,
            std::io::SeekFrom::End(n) => self.0.saturating_add_signed(n),
            std::io::SeekFrom::Current(n) => self.1.saturating_add_signed(n),
        };
        Ok(self.1)
    }
}
#[test]
fn the_archive_length_ceiling_needs_no_large_file() -> Test {
    let limit = regen_core::capacity::RUN_BYTES;
    let over = Archive::open(Length(limit + 1, 0))
        .err()
        .ok_or("admitted")?;
    assert_eq!(over.code, "limit_exceeded");
    assert!(over.message.contains("archive"), "{}", over.message);
    let at = Archive::open(Length(limit, 0)).err().ok_or("admitted")?;
    assert_eq!(at.code, "run_record", "{}", at.message);
    Ok(())
}
/// Every case the builders write, once.
const CASES: &[&str] = &[
    "made by",
    "creator OS",
    "central needed",
    "local needed",
    "encrypted",
    "descriptor flag",
    "other flags",
    "local flags",
    "local method",
    "DOS time",
    "DOS date",
    "local time",
    "local date",
    "local CRC",
    "stream CRC",
    "local compressed length",
    "local logical length",
    "local name length",
    "local extra",
    "local name",
    "truncated stream",
    "surplus compressed data",
    "malformed stream",
    "expanded length",
    "expanded cap",
    "ZIP64 length",
    "entry extra",
    "entry comment",
    "entry disk",
    "internal attributes",
    "external low bits",
    "symlink entry",
    "directory entry",
    "overlapping offsets",
    "offset gap",
    "local signature",
    "central signature",
    "end disk",
    "directory disk",
    "disk count",
    "raw count limit",
    "unaccounted entry",
    "central size",
    "archive comment",
    "prefix",
    "padding",
    "central order",
    "ZIP64 end records",
    "archive cap",
    "digest",
    "missing",
    "extra",
    "duplicate",
    "escape",
    "stored",
    "trailer",
    "field",
    "unchecked",
    "unsorted",
    "unbound",
    "pointer",
    "role",
    "repeated field",
    "newline",
    "physical order",
    "case alias",
    "device alias",
    "file-directory conflict",
    "absolute name",
    "empty component",
    "dot component",
    "trailing dot",
    "invalid punctuation",
    "too long",
    "wrong tag",
    "default origin",
    "named option",
    "bad option spelling",
    "noncanonical option",
    "duplicate option",
    "unknown option",
    "path option",
    "selection",
    "binding",
    "invalid outcome",
    "wrong outcome",
    "observation stage",
    "null observation",
    "bad observation path",
    "member length",
    "invalid stage",
    "misplaced stage",
    "manifest not first",
    "extra run",
    "archive file comment",
    "real entry extra",
    "real entry comment",
    "missing slot",
    "producer",
    "missing disposition",
    "wrong target",
    "bad reason",
    "invalid span",
    "wrong edge owner",
    "wrong edge source",
    "wrong edge index",
    "invalid edge span",
    "reason past dictionary",
    "operation past dictionary",
    "edge reason past dictionary",
    "inventory substituted",
    "observation repeated name",
    "run newline",
    "run repeated field",
    "manifest bom",
    "reordered keys",
    "manifest field",
    "manifest missing field",
    "outputs unsorted",
    "bindings unsorted",
    "checks unsorted",
    "unknown phase",
    "root claims a stage",
    "check stage grammar",
    "no run",
    "run elsewhere",
    "unknown operation",
    "options unsorted",
    "empty options",
    "empty slot",
    "output digest",
    "input length",
    "unselected check",
    "observation role",
    "missing observation member",
    "pointer syntax",
    "observation reparsed",
    "control marker",
    "run role at another path",
];
fn python() -> String {
    std::env::var("REGEN_TEST_PYTHON").unwrap_or_else(|_| {
        if std::process::Command::new("python3")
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
#[test]
fn altered_archives_are_refused_for_their_tabled_reason() -> Test {
    let clean = Clean::new()?;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/test_run_evidence.py");
    let status = std::process::Command::new(python())
        .arg("-B")
        .arg(&script)
        .arg("--write")
        .arg(&clean.0)
        .status()?;
    assert!(
        status.success(),
        "{} could not write the altered archives",
        script.display()
    );
    let table = fs::read_to_string(clean.0.join("cases.tsv"))?;
    let mut seen = std::collections::BTreeSet::new();
    let mut wrong = Vec::new();
    let mut rows = vec![
        "case\tbuilder reason\tcontract section\trefused in section\tcode\tmessage".to_owned(),
    ];
    for line in table.lines() {
        let mut columns = line.split('\t');
        let (Some(case), Some(reason), Some(file)) =
            (columns.next(), columns.next(), columns.next())
        else {
            return Err(format!("malformed case row {line}").into());
        };
        assert!(seen.insert(case.to_owned()), "case {case} written twice");
        let refused = if file == "-" {
            // Written without its file: the length alone is the alteration.
            Archive::open(Length(regen_core::capacity::RUN_BYTES + 1, 0))
        } else {
            Archive::open(fs::File::open(clean.0.join(file))?)
        };
        let section =
            section_of_reason(reason).ok_or(format!("{case}: reason {reason} in no section"))?;
        rows.push(match &refused {
            Ok(_) => format!("{case}\t{reason}\t{section}\taccepted\t\t"),
            Err(e) => format!(
                "{case}\t{reason}\t{section}\t{}\t{}\t{}",
                section_of_refusal(e),
                e.code,
                e.message
            ),
        });
        let named = |e: &regen_core::Error| {
            REASONS
                .iter()
                .find(|(r, _)| *r == reason)
                .is_some_and(|(_, words)| words.iter().any(|w| e.message.contains(w)))
        };
        match refused {
            Ok(_) => wrong.push(format!("{case}: accepted")),
            Err(e) if !named(&e) => wrong.push(format!(
                "{case}: {reason} refused as {}: {}",
                e.code, e.message
            )),
            Err(e) if section_of_refusal(&e) != section => wrong.push(format!(
                "{case}: {reason} ({section}) refused as {} ({}): {}",
                e.code,
                section_of_refusal(&e),
                e.message
            )),
            Err(_) => (),
        }
    }
    // `REGEN_REFUSAL_TABLE` names a file that receives one row a case.
    if let Some(path) = std::env::var_os("REGEN_REFUSAL_TABLE") {
        fs::write(path, rows.join("\n") + "\n")?;
    }
    assert!(
        wrong.is_empty(),
        "refusals without their reason or outside their section:\n{}",
        wrong.join("\n")
    );
    let expected: std::collections::BTreeSet<_> = CASES.iter().map(|c| (*c).to_owned()).collect();
    assert_eq!(seen, expected, "the builders' cases differ from this table");
    Ok(())
}
