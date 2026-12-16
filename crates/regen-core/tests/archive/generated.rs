// SPDX-License-Identifier: Apache-2.0
use super::{Test, Tmp, with_complete};
use regen_core::{
    evidence::{
        Binding, Check, Inputs, Member, Observation, Parameters, Producer, Record, Run, Selection,
    },
    sha256,
};
use serde::Deserialize;
use std::{
    fs,
    io::{Cursor, Read},
    process::Command,
};
use zip::ZipArchive;

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

struct Seed(u64);
impl Seed {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        let mut bytes = vec![0; n];
        for chunk in bytes.chunks_mut(8) {
            chunk.copy_from_slice(self.next().to_le_bytes().split_at(chunk.len()).0);
        }
        bytes
    }
}

struct Payload {
    stage: String,
    path: String,
    role: &'static str,
    len: usize,
}
fn compact_payload(role: &str) -> Option<&'static [u8]> {
    Some(match role {
        "source-unit-table" => {
            include_bytes!("../../contracts/fixtures/compact/example.source-units.json")
        }
        "output-unit-table" => {
            include_bytes!("../../contracts/fixtures/compact/example.output-units.json")
        }
        "dispositions" => {
            include_bytes!("../../contracts/fixtures/compact/example.dispositions.json")
        }
        "provenance" => include_bytes!("../../contracts/fixtures/compact/example.provenance.json"),
        _ => return None,
    })
}
impl Payload {
    fn new(stage: &str, path: &str, role: &'static str, len: usize) -> Self {
        Self {
            stage: stage.into(),
            path: if stage == "main" {
                path.into()
            } else {
                format!("{stage}/{path}")
            },
            role,
            len,
        }
    }
    fn member(&self) -> Member<'_> {
        Member {
            stage: &self.stage,
            path: &self.path,
            role: self.role,
            bytes: (self.role != "run").then_some(self.len as u64),
        }
    }
}
fn run(inputs: &Inputs, operation: &str) -> Run {
    Run::new(
        inputs,
        operation.into(),
        Selection {
            evidence: "complete".into(),
            capacity: "bounded".into(),
            origin: "explicit".into(),
            parameters: Parameters::default(),
            checks: vec![],
            site_capacity: None,
        },
        vec![],
        vec![],
    )
}
fn layout(seed: &mut Seed, run: &mut Run, inputs: &Inputs) -> Vec<Payload> {
    let mut rows = vec![Payload::new("main", "run.json", "run", 0)];
    let mut add =
        |stage: &str, path: &str, role, len| rows.push(Payload::new(stage, path, role, len));
    match run.operation.as_str() {
        "regen.measure-set" => {
            add("main", "regen-metrics-set.json", "metrics-set", 1);
            for i in 0..2 + seed.next() % 3 {
                add(
                    &format!("case/{i}/main"),
                    "regen-metrics.json",
                    "member-metrics",
                    1,
                );
                for j in 0..=seed.next() % 3 {
                    add(
                        &format!("case/{i}/layer/{j}/forward"),
                        "result",
                        "primary",
                        65_535,
                    );
                }
            }
        }
        "regen.roundtrip" => {
            add("main", "regen-roundtrip.json", "roundtrip", 1);
            for stage in ["forward", "inverse"] {
                for (role, path) in [
                    ("output-inventory", "format-inventory.json"),
                    ("dispositions", "format-dispositions.json"),
                    ("provenance", "format-provenance.json"),
                    ("source-unit-table", "format-source-units.json"),
                    ("output-unit-table", "format-output-units.json"),
                ] {
                    add(
                        stage,
                        path,
                        role,
                        compact_payload(role).map_or(65_536, <[u8]>::len),
                    );
                }
            }
        }
        "regen.site" => {
            run.selection.parameters.options = Some(vec![["command".into(), "\"site\"".into()]]);
            // The site report is replaced by a real one; the first page report (opaque to
            // the reader) keeps a member longer than the writer's 64 KiB feed chunk.
            add("main", "site.json", "site-report", 1);
            for page in 0..2 + seed.next() % 5 {
                let len = if page == 0 { 65_537 } else { 1 };
                add("main", &format!("pages/{page}.json"), "page-report", len);
            }
        }
        _ => {
            // Exactly 65,534 locals, including the manifest and run.json.
            for i in 0..65_532 {
                add("main", &format!("out/{i}"), "primary", 0);
            }
            return rows;
        }
    }
    run.bindings.push(Binding::new(
        inputs,
        "checker".into(),
        "check".into(),
        Some(1),
        sha256(b"c"),
    ));
    for i in 0..2 + seed.next() % 5 {
        let path = format!("native-observations/{i}.json");
        let id = format!("check-{i}");
        add("main", &path, "native-observation", 8);
        run.selection.checks.push(["main".into(), id.clone()]);
        run.checks.push(Check {
            checker: ["checker".into(), "check".into()],
            id,
            stage: "main".into(),
            outcome: "passed".into(),
            observation: Some(Observation {
                path,
                pointer: String::new(),
            }),
        });
    }
    rows
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Fallible<[u8; N]> {
    let mut field = [0; N];
    bytes.read_exact(&mut field)?;
    Ok(field)
}
fn common(header: &mut &[u8]) -> Fallible<(u32, u32, u32)> {
    // Extract version, flags, method, DOS time/date, CRC and the two sizes.
    assert_eq!(take::<10>(header)?, [20, 0, 0, 0, 8, 0, 0, 0, 33, 0]);
    Ok((
        u32::from_le_bytes(take(header)?),
        u32::from_le_bytes(take(header)?),
        u32::from_le_bytes(take(header)?),
    ))
}
fn name_fields(src: &mut &[u8], name: &str) -> Test {
    assert_eq!(usize::from(u16::from_le_bytes(take(src)?)), name.len());
    assert_eq!(take::<2>(src)?, [0; 2]); // no extras
    Ok(())
}
fn consume(src: &mut &[u8], name: &str) -> Test {
    *src = src.strip_prefix(name.as_bytes()).ok_or("wrong ZIP name")?;
    Ok(())
}
#[derive(Deserialize)]
struct Manifest<'a> {
    #[serde(borrow)]
    members: Vec<Row<'a>>,
}
#[derive(Deserialize)]
struct Row<'a> {
    path: &'a str,
    stage: &'a str,
    role: &'a str,
    bytes: u64,
    sha256: &'a str,
}

type Bodies = std::collections::BTreeMap<String, Vec<u8>>;

// Replace the bodies of the roles whose population the payload checks enumerate (the site
// report, the metrics set, and the inverse stage's compact records, which come from another
// frozen conversion) and record each replaced body's actual length. Every other member keeps
// its generated length; the 65,537-byte page report spans two of the writer's 64 KiB feed chunks.
fn bodies(
    rows: &mut [Payload],
    run: &mut Run,
    inputs: &Inputs,
    payload: &[u8],
) -> Fallible<Bodies> {
    let mut out = Bodies::new();
    for row in rows.iter() {
        if row.stage == "inverse" && compact_payload(row.role).is_some() {
            let name = row.path.rsplit('/').next().ok_or("member")?;
            out.insert(row.path.clone(), super::body(super::PIN, name)?);
        }
    }
    for row in rows.iter() {
        let body = match row.role {
            "site-report" => {
                let pages:Vec<_>=rows.iter().filter(|r|r.role=="page-report").map(|page|serde_json::json!({"report":{"destination":page.path,"artifact":{"bytes":page.len,"sha256":sha256(payload.get(..page.len).unwrap_or_default())}}})).collect();
                Some(
                    serde_json::json!({"format":"regen.site-report/2","mode":"deployed","page_reports":pages}),
                )
            }
            "metrics-set" => {
                let mut cases = Vec::new();
                let mut selection = Vec::new();
                for (n, member) in rows
                    .iter()
                    .filter(|r| r.role == "member-metrics")
                    .enumerate()
                {
                    let id = format!("case-{n}");
                    run.bindings.push(Binding::new(
                        inputs,
                        "source".into(),
                        format!("cases/{id}/source"),
                        Some(2),
                        sha256(b"{}"),
                    ));
                    let body = serde_json::to_vec(
                        &serde_json::json!({"id":id,"disposition":"unsupported"}),
                    )?;
                    cases.push(serde_json::json!({"id":id,"disposition":"unsupported","record_sha256":sha256(&body)}));
                    selection.push(serde_json::json!({"id":id,"source":["source",format!("cases/{id}/source")]}));
                    out.insert(member.path.clone(), body);
                }
                run.selection.parameters.options =
                    Some(vec![["cases".into(), serde_json::to_string(&selection)?]]);
                Some(
                    serde_json::json!({"format":"regen.transformation-metrics-set/1","population":{"cases":cases.len()},"members":cases}),
                )
            }
            "provenance" => {
                let data = out
                    .get(&row.path)
                    .map(Vec::as_slice)
                    .or_else(|| compact_payload(row.role))
                    .ok_or("empty provenance")?;
                let p: serde_json::Value = serde_json::from_slice(data)?;
                for at in ["/3/0", "/4/0"] {
                    let a = p.pointer(at).ok_or("artifact dictionary")?;
                    let text = |key: &str| a.get(key).and_then(serde_json::Value::as_str);
                    run.bindings.push(Binding::new(
                        inputs,
                        text("role").ok_or("role")?.into(),
                        format!("{}/{}", row.stage, text("id").ok_or("id")?),
                        a.get("bytes").and_then(serde_json::Value::as_u64),
                        text("sha256").ok_or("digest")?.into(),
                    ));
                }
                run.bindings.push(Binding::new(
                    inputs,
                    "invocation".into(),
                    format!("{}/serialize", row.stage),
                    None,
                    p.get(2)
                        .and_then(serde_json::Value::as_str)
                        .ok_or("invocation")?
                        .into(),
                ));
                None
            }
            _ => None,
        };
        if let Some(b) = body {
            out.insert(row.path.clone(), serde_json::to_vec(&b)?);
        }
    }
    for row in rows.iter_mut() {
        if let Some(b) = out.get(&row.path) {
            row.len = b.len();
        }
    }
    run.bindings
        .sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
    // Every retained member is bound in its stage, with the bytes the writer will be given.
    let members: Vec<Member<'_>> = rows.iter().map(Payload::member).collect();
    *run = super::payloads::bound(run, &members, |m| {
        let size = usize::try_from(m.bytes.unwrap_or_default()).unwrap_or_default();
        Some(if let Some(body) = out.get(m.path) {
            body.clone()
        } else if let Some(compact) = compact_payload(m.role) {
            compact.to_vec()
        } else {
            payload.split_at(size).0.to_vec()
        })
    })?;
    Ok(out)
}

fn inspect(
    bytes: &[u8],
    members: &[Member<'_>],
    payload: &[u8],
    run: &Run,
    observed: &Bodies,
) -> Test {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    let mut verified = regen_core::evidence::read::Archive::open(Cursor::new(bytes))?;
    if run.operation == "regen.roundtrip" {
        let mut forward = Vec::new();
        let mut inverse = Vec::new();
        verified.expand("forward/format-dispositions.json", &mut forward)?;
        verified.expand("inverse/format-dispositions.json", &mut inverse)?;
        assert_eq!(
            forward,
            include_bytes!("../../contracts/fixtures/compact/example.dispositions.per-unit.json")
                .as_slice()
        );
        assert_eq!(
            sha256(&inverse),
            "d9ca392c7432bb25160359e1fd87762a6c91e58815025c8e56bbb1913e1c9469"
        );
    }
    let count = members.len() + 1;
    assert_eq!(zip.len(), count);
    let mut manifest = Vec::new();
    zip.by_index(0)?.read_to_end(&mut manifest)?;
    let doc: Manifest<'_> = serde_json::from_slice(&manifest)?;
    assert_eq!(doc.members.len(), members.len());
    let run_json = serde_json::to_vec(run)?;
    let mut decoded = Vec::new();
    let mut locals = bytes;
    let mut directory = Vec::with_capacity(count);
    for i in 0..count {
        let mut file = zip.by_index(i)?;
        decoded.clear();
        file.read_to_end(&mut decoded)?; // inflate and check CRC
        let name = if i == 0 {
            "manifest.json"
        } else {
            let row = doc.members.get(i - 1).ok_or("manifest row")?;
            let m = members.get(i - 1).ok_or("layout member")?;
            assert_eq!((row.stage, row.path, row.role), (m.stage, m.path, m.role));
            assert_eq!(row.bytes, decoded.len() as u64);
            assert_eq!(row.sha256, sha256(&decoded));
            let supplied = observed.get(m.path);
            let expected = match m.role {
                _ if supplied.is_some() => supplied.ok_or("selected body")?.as_slice(),
                "run" => run_json.as_slice(),
                "native-observation" => br#""passed""#,
                role if compact_payload(role).is_some() => {
                    compact_payload(role).ok_or("compact fixture")?
                }
                _ => payload
                    .get(..usize::try_from(m.bytes.ok_or("unknown length")?)?)
                    .ok_or("bad length")?,
            };
            assert_eq!(decoded, expected);
            m.path
        };
        let mut logical = Vec::new();
        verified.read(name, &mut logical)?;
        assert_eq!(logical, decoded);
        assert_eq!(file.name()?, name);
        let offset = u32::try_from(bytes.len() - locals.len())?;
        assert_eq!(file.header_start(), u64::from(offset));
        assert_eq!(take::<4>(&mut locals)?, *b"PK\x03\x04");
        let identity = common(&mut locals)?;
        assert_eq!(
            identity,
            (
                file.crc32(),
                u32::try_from(file.compressed_size())?,
                u32::try_from(decoded.len())?
            )
        );
        name_fields(&mut locals, name)?;
        consume(&mut locals, name)?;
        locals = locals
            .get(usize::try_from(identity.1)?..)
            .ok_or("truncated local")?;
        directory.push((name, offset, identity));
    }
    let start = bytes.len() - locals.len();
    for (name, offset, identity) in directory {
        assert_eq!(take::<6>(&mut locals)?, *b"PK\x01\x02\x14\x03");
        assert_eq!(common(&mut locals)?, identity);
        name_fields(&mut locals, name)?;
        assert_eq!(take::<6>(&mut locals)?, [0; 6]); // comment length, disk, internal attributes
        assert_eq!(u32::from_le_bytes(take(&mut locals)?), 0o100_644 << 16);
        assert_eq!(u32::from_le_bytes(take(&mut locals)?), offset);
        consume(&mut locals, name)?;
    }
    let size = bytes.len() - locals.len() - start;
    assert_eq!(take::<8>(&mut locals)?, *b"PK\x05\x06\0\0\0\0");
    for _ in 0..2 {
        assert_eq!(usize::from(u16::from_le_bytes(take(&mut locals)?)), count);
    }
    assert_eq!(u32::from_le_bytes(take(&mut locals)?), u32::try_from(size)?);
    assert_eq!(
        u32::from_le_bytes(take(&mut locals)?),
        u32::try_from(start)?
    );
    assert_eq!(locals, &[0; 2]); // no comment or trailer
    Ok(())
}

#[test]
fn seeded_layouts_repeat_and_round_trip_at_the_entry_ceiling() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = Producer {
            version: "2.0.0".into(),
            sha256: sha256(b"generator"),
        };
        let mut seed = Seed(0xa641_2710_6fcd);
        let payload = seed.bytes(65_537);
        for op in [
            "regen.measure-set",
            "regen.roundtrip",
            "regen.site",
            "regen.build",
        ] {
            let mut run = run(inputs, op);
            let mut rows = layout(&mut seed, &mut run, inputs);
            let observed = bodies(&mut rows, &mut run, inputs, &payload)?;
            rows.sort_unstable_by(|a, b| (&a.stage, &a.path).cmp(&(&b.stage, &b.path)));
            let members: Vec<_> = rows.iter().map(Payload::member).collect();
            if op == "regen.site" {
                assert!(
                    members
                        .iter()
                        .any(|m| m.bytes.is_some_and(|n| n > 64 * 1024))
                );
            }
            let record = Record::new(inputs, &producer, op, &[], &[]);
            let write = || {
                writer.write(&dest, record, &run, &members, |m| {
                    let size = usize::try_from(m.bytes.unwrap_or_default()).unwrap_or_default();
                    Ok(Cursor::new(if let Some(body) = observed.get(m.path) {
                        body.as_slice()
                    } else if m.role == "native-observation" {
                        br#""passed""#
                    } else if let Some(compact) = compact_payload(m.role) {
                        compact
                    } else {
                        payload.split_at(size).0
                    }))
                })
            };
            write()?;
            let first = fs::read(&dest)?;
            write()?;
            assert!(fs::read(&dest)? == first, "{op} is not deterministic");
            inspect(&first, &members, &payload, &run, &observed)?;
        }
        Ok(())
    })
}

/// A round trip's selected stages each hold their format inventory: an absent inverse stage,
/// an absent selected preformat stage, and a product row at the forward inventory's path are
/// refused by both sides.
#[test]
fn round_trip_stages_without_their_inventory_are_refused() -> Test {
    let mut seed = Seed(0x5eed_f57a);
    let payload = seed.bytes(65_537);
    for (case, reason) in [
        ("inverse absent", "missing selected roundtrip stage"),
        ("preformat absent", "missing selected roundtrip stage"),
        (
            "product at the inventory path",
            "a roundtrip stage holds its format inventory at format-inventory.json",
        ),
    ] {
        with_complete(|writer, inputs| {
            let dir = Tmp::new()?;
            let dest = dir.0.join("record.zip");
            let producer = Producer {
                version: "2.0.0".into(),
                sha256: sha256(b"generator"),
            };
            let mut run = run(inputs, "regen.roundtrip");
            let mut rows = layout(&mut seed, &mut run, inputs);
            let observed = bodies(&mut rows, &mut run, inputs, &payload)?;
            match case {
                "inverse absent" => rows.retain(|r| r.stage != "inverse"),
                "preformat absent" => {
                    run.selection.parameters.options =
                        Some(vec![["preformat".into(), "\"yaml\"".into()]]);
                }
                _ => {
                    rows.retain(|r| r.stage != "forward");
                    rows.push(Payload::new(
                        "forward",
                        "format-inventory.json",
                        "primary",
                        1,
                    ));
                }
            }
            rows.sort_unstable_by(|a, b| (&a.stage, &a.path).cmp(&(&b.stage, &b.path)));
            let mut all = Bodies::new();
            for row in &rows {
                let body = if let Some(body) = observed.get(&row.path) {
                    body.clone()
                } else if row.role == "native-observation" {
                    br#""passed""#.to_vec()
                } else if let Some(compact) = compact_payload(row.role) {
                    compact.to_vec()
                } else {
                    payload.get(..row.len).unwrap_or_default().to_vec()
                };
                all.insert(row.path.clone(), body);
            }
            let members: Vec<_> = rows.iter().map(Payload::member).collect();
            let record = Record::new(inputs, &producer, "regen.roundtrip", &[], &[]);
            let refused =
                super::payloads::same_refusal(writer, &dest, record, &run, &members, &all)?;
            assert_eq!(refused, reason, "{case}");
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn over_budget_archive_leaves_only_previous_output_without_stderr() -> Test {
    const CHILD: &str = "REGEN_TEST_PACKED_REFUSAL_DIR";
    let Some(dir) = std::env::var_os(CHILD) else {
        let dir = Tmp::new()?;
        fs::write(dir.0.join("record.zip"), b"previous")?;
        let child = Command::new(std::env::current_exe()?).args(["--exact", "archive::generated::over_budget_archive_leaves_only_previous_output_without_stderr", "--nocapture"]).env(CHILD, &dir.0).output()?;
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        assert!(
            child.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        assert_eq!(fs::read(dir.0.join("record.zip"))?, b"previous");
        assert_eq!(dir.0.read_dir()?.count(), 1);
        return Ok(());
    };
    with_complete(|writer, inputs| {
        let producer = Producer {
            version: "2.0.0".into(),
            sha256: sha256(b"generator"),
        };
        let run = run(inputs, "regen.render");
        let record = Record::new(inputs, &producer, &run.operation, &[], &[]);
        let noise = Seed(0x6510_2317_902d).bytes(16 * 1024 * 1024 + 65_536);
        let members = [
            Member {
                role: "render-report",
                stage: "main",
                path: "report",
                bytes: Some(noise.len() as u64),
            },
            Member {
                role: "run",
                stage: "main",
                path: "run.json",
                bytes: None,
            },
        ];
        let run = super::payloads::bound(&run, &members, |_| Some(noise.clone()))?;
        let error = writer
            .write(
                &std::path::PathBuf::from(dir).join("record.zip"),
                record,
                &run,
                &members,
                |_| Ok(Cursor::new(&noise)),
            )
            .err()
            .ok_or("accepted incompressible report")?;
        assert_eq!(error.code, "limit_exceeded");
        assert!(error.message.contains("complete/render-report"));
        Ok(())
    })
}
