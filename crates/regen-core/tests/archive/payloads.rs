// SPDX-License-Identifier: Apache-2.0
//! The writer refuses each payload that the reader refuses, with the same reason. Each case is
//! written twice: through the writer, and packaged in the record's ZIP profile without the
//! writer's payload checks, for the reader.
use super::{Test, Tmp, with_complete, with_fixture};
use regen_core::{
    evidence::{
        Binding, Check, Complete, Inputs, Member, Observation, Parameters, Record, Run, Selection,
        read::Archive,
    },
    sha256,
};
use std::{
    collections::BTreeMap,
    error::Error,
    io::{Cursor, Write},
    path::Path,
};
use zip::{CompressionMethod, DateTime, System, ZipWriter, write::SimpleFileOptions};

pub(super) type Bodies = BTreeMap<String, Vec<u8>>;

/// Lay out the members as the profile requires, as another conforming encoder would.
fn package(
    record: Record<'_>,
    run: &Run,
    members: &[Member<'_>],
    bodies: &Bodies,
) -> Result<Vec<u8>, Box<dyn Error>> {
    let run_json = serde_json::to_vec(run)?;
    let mut payloads = Vec::new();
    let mut rows = Vec::new();
    for m in members {
        let body = if m.role == "run" {
            run_json.as_slice()
        } else {
            bodies.get(m.path).ok_or("missing body")?.as_slice()
        };
        rows.push(serde_json::json!({"bytes":body.len(),"path":m.path,"role":m.role,"sha256":sha256(body),"stage":m.stage}));
        payloads.push((m.path, body));
    }
    let manifest = serde_json::to_vec(&serde_json::json!({
        "evidence":"complete","format":"regen.run-evidence/1","inputs":record.inputs,"members":rows,
        "operation":record.operation,"outputs":record.outputs,"producer":record.producer}))?;
    let options = SimpleFileOptions::default()
        .system(System::Unix)
        .external_attributes(0o100_644 << 16)
        .last_modified_time(DateTime::default())
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(9));
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, body) in std::iter::once(("manifest.json", manifest.as_slice())).chain(payloads) {
        zip.start_file(path, options)?;
        zip.write_all(body)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// The stage a binding key belongs to: its longest prefix of the stage grammar, else bare `main`.
pub(super) fn key_stage(key: &str) -> &str {
    let stage = |prefix: &str| {
        let mut parts: Vec<&str> = prefix.split('/').collect();
        let Some(phase) = parts.pop() else {
            return false;
        };
        let number = |n: &str| {
            n == "0"
                || (!n.starts_with('0') && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        };
        let ok = matches!(phase, "main" | "preformat" | "forward" | "inverse");
        match parts.as_slice() {
            [] => ok,
            ["case" | "layer", n] => ok && number(n),
            ["case", n, "layer", m] => ok && number(n) && number(m),
            _ => false,
        }
    };
    key.match_indices('/')
        .take(5)
        .map(|(i, _)| &key[..i])
        .find(|prefix| stage(prefix))
        .unwrap_or("main")
}
/// The run with a binding for each retained member whose role the given run binds nowhere in
/// the member's stage, under the member's path: every retained member is bound, as a writer
/// binds it.
pub(super) fn bound(
    run: &Run,
    members: &[Member<'_>],
    body: impl Fn(&Member<'_>) -> Option<Vec<u8>>,
) -> Result<Run, Box<dyn Error>> {
    let original = copy(run)?;
    let mut run = copy(run)?;
    for m in members {
        // A role the test binds in the stage stays as the test bound it, so that a mismatch is kept.
        if matches!(
            m.role,
            "run" | "native-observation" | "converted-output" | "manifest"
        ) || original
            .bindings
            .iter()
            .any(|b| b.role == m.role && key_stage(&b.key) == m.stage)
        {
            continue;
        }
        let Some(data) = body(m) else { continue };
        run.bindings.push(serde_json::from_value(serde_json::json!({
            "bytes":data.len(),"key":m.path,"role":m.role,"sha256":sha256(&data)}))?);
    }
    run.bindings
        .sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
    Ok(run)
}
/// [`bound`] over the bodies of a test.
pub(super) fn bound_bodies(
    run: &Run,
    members: &[Member<'_>],
    bodies: &Bodies,
) -> Result<Run, Box<dyn Error>> {
    bound(run, members, |m| bodies.get(m.path).cloned())
}
/// Both sides refuse, for the same reason, and the writer leaves no destination.
pub(super) fn same_refusal(
    writer: Complete,
    dest: &Path,
    record: Record<'_>,
    run: &Run,
    members: &[Member<'_>],
    bodies: &Bodies,
) -> Result<String, Box<dyn Error>> {
    let run = &bound_bodies(run, members, bodies)?;
    let written = writer.write(dest, record, run, members, |m| {
        Ok(Cursor::new(bodies.get(m.path).cloned().unwrap_or_default()))
    });
    let read = Archive::open(Cursor::new(package(record, run, members, bodies)?));
    let written = written.err().ok_or("the writer accepted the payload")?;
    let read = read.err().ok_or("the reader accepted the payload")?;
    assert_eq!((written.code, &written.message), (read.code, &read.message));
    assert!(!dest.exists());
    Ok(written.message)
}
fn copy(run: &Run) -> Result<Run, Box<dyn Error>> {
    Ok(serde_json::from_value(serde_json::to_value(run)?)?)
}

#[test]
fn the_writer_refuses_each_conversion_payload_the_reader_refuses() -> Test {
    with_fixture(|writer, dir, record, run, members, bodies| {
        let dest = dir.join("regen-evidence.zip");
        // A changed run document has another length: let the writer measure it.
        let members: Vec<_> = members
            .iter()
            .map(|m| Member {
                bytes: m.bytes.filter(|_| m.role != "run"),
                ..*m
            })
            .collect();
        // The unchanged members pass both.
        Archive::open(Cursor::new(package(record, &run, &members, bodies)?))?;
        let mut failed = copy(&run)?;
        failed.checks.first_mut().ok_or("check")?.outcome = "failed".into();
        assert_eq!(
            same_refusal(writer, &dest, record, &failed, &members, bodies)?,
            "native result"
        );
        let mut pointer = copy(&run)?;
        pointer
            .checks
            .first_mut()
            .and_then(|c| c.observation.as_mut())
            .ok_or("observation")?
            .pointer = "/nodes/9".into();
        assert_eq!(
            same_refusal(writer, &dest, record, &pointer, &members, bodies)?,
            "bad pointer into native observation"
        );
        let mut short = bodies.clone();
        let rows = short
            .get_mut("format-dispositions.json")
            .ok_or("dispositions")?;
        let mut value: Vec<serde_json::Value> = serde_json::from_slice(rows)?;
        value.pop();
        *rows = serde_json::to_vec(&value)?;
        let len = rows.len() as u64;
        let resized: Vec<_> = members
            .iter()
            .map(|m| Member {
                bytes: if m.path == "format-dispositions.json" {
                    Some(len)
                } else {
                    m.bytes
                },
                ..*m
            })
            .collect();
        assert_eq!(
            same_refusal(writer, &dest, record, &run, &resized, &short)?,
            "disposition population"
        );
        Ok(())
    })
}

fn bare_run(inputs: &Inputs, operation: &str, options: Option<Vec<[String; 2]>>) -> Run {
    Run::new(
        inputs,
        operation.into(),
        Selection {
            capacity: "bounded".into(),
            checks: vec![],
            evidence: "complete".into(),
            origin: "explicit".into(),
            parameters: Parameters {
                options,
                ..Parameters::default()
            },
            site_capacity: None,
        },
        vec![],
        vec![],
    )
}
const RUN: Member<'static> = Member {
    path: "run.json",
    role: "run",
    stage: "main",
    bytes: None,
};
fn member<'a>(path: &'a str, role: &'a str, bodies: &Bodies) -> Member<'a> {
    Member {
        path,
        role,
        stage: if path.starts_with("case/") {
            "case/0/main"
        } else {
            "main"
        },
        bytes: bodies.get(path).map(|b| b.len() as u64),
    }
}
fn site_report(pages: &[(&str, &[u8])], mode: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let pages: Vec<_> = pages
        .iter()
        .map(|(path, body)| serde_json::json!({"report":{"artifact":{"bytes":body.len(),"sha256":sha256(body)},"destination":path}}))
        .collect();
    Ok(serde_json::to_vec(
        &serde_json::json!({"format":"regen.site-report/2","mode":mode,"page_reports":pages}),
    )?)
}

const PAGE: &[u8] = b"<p>page</p>";
const OTHER: &[u8] = b"<p>other</p>";
fn producer() -> regen_core::evidence::Producer {
    regen_core::evidence::Producer {
        sha256: sha256(b"producer"),
        version: "2.1.0".into(),
    }
}
fn site_bodies() -> Result<Bodies, Box<dyn Error>> {
    let mut bodies = Bodies::new();
    bodies.insert("pages/0.html".into(), PAGE.to_vec());
    bodies.insert("pages/1.html".into(), OTHER.to_vec());
    bodies.insert(
        "site.json".into(),
        site_report(
            &[("pages/0.html", PAGE), ("pages/1.html", OTHER)],
            "deployed",
        )?,
    );
    Ok(bodies)
}
fn site(bodies: &Bodies) -> Vec<Member<'_>> {
    let mut members = vec![
        member("pages/0.html", "page-report", bodies),
        member("pages/1.html", "page-report", bodies),
        RUN,
        member("site.json", "site-report", bodies),
    ];
    if bodies.contains_key("native-observation.json") {
        members.insert(
            0,
            member("native-observation.json", "native-observation", bodies),
        );
    }
    members
}
fn site_options() -> Vec<[String; 2]> {
    vec![["command".into(), "\"site\"".into()]]
}

#[test]
fn site_capacity_must_match_the_report_version_when_selected() -> Test {
    use regen_core::capacity::SiteCapacity;

    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let record = Record::new(inputs, &producer, "regen.site", &[], &[]);
        let mut run = bare_run(inputs, "regen.site", Some(site_options()));
        let mut bodies = site_bodies()?;
        let body = bodies.get_mut("site.json").ok_or("site report")?;
        let mut report: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(body)?;
        let capacity = SiteCapacity::BoundedV2;
        report.insert(
            "generation".into(),
            serde_json::json!({"capacity": capacity.id(), "limits": capacity.limits()}),
        );
        *body = serde_json::to_vec(&report)?;
        let members = site(&bodies);
        for id in [None, Some(capacity.id().into())] {
            run.selection.site_capacity = id;
            let bound = bound_bodies(&run, &members, &bodies)?;
            Archive::open(Cursor::new(package(record, &bound, &members, &bodies)?))?;
        }
        run.selection.site_capacity = Some(SiteCapacity::BoundedV1.id().into());
        assert_eq!(
            same_refusal(writer, &dest, record, &run, &members, &bodies)?,
            "site report capacity differs from selection.site_capacity"
        );
        Ok(())
    })
}

#[test]
fn the_writer_refuses_each_site_population_the_reader_refuses() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let run = bare_run(inputs, "regen.site", Some(site_options()));
        let record = Record::new(inputs, &producer, "regen.site", &[], &[]);
        let mut bodies = site_bodies()?;
        writer.write(
            &dest,
            record,
            &bound_bodies(&run, &site(&bodies), &bodies)?,
            &site(&bodies),
            |m| Ok(Cursor::new(bodies.get(m.path).cloned().unwrap_or_default())),
        )?;
        Archive::open(std::fs::File::open(&dest)?)?;
        std::fs::remove_file(&dest)?;
        for (report, reason) in [
            (
                site_report(&[("pages/0.html", PAGE)], "deployed")?,
                "site page or offline packet population mismatch",
            ),
            (
                site_report(
                    &[("pages/0.html", PAGE), ("pages/1.html", PAGE)],
                    "deployed",
                )?,
                "page report identity or population mismatch",
            ),
            (
                site_report(
                    &[("pages/0.html", PAGE), ("pages/1.html", OTHER)],
                    "offline",
                )?,
                "site page or offline packet population mismatch",
            ),
        ] {
            bodies.insert("site.json".into(), report);
            let members = site(&bodies);
            assert_eq!(
                same_refusal(writer, &dest, record, &run, &members, &bodies)?,
                reason
            );
        }
        Ok(())
    })
}

/// A check's pointer resolves to its outcome, or to an object whose `outcome` it is.
#[test]
fn the_writer_refuses_each_check_target_the_reader_refuses() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let record = Record::new(inputs, &producer, "regen.site", &[], &[]);
        let mut checked = bare_run(inputs, "regen.site", Some(site_options()));
        checked.bindings.push(Binding::new(
            inputs,
            "checker".into(),
            "links".into(),
            Some(1),
            sha256(b"c"),
        ));
        checked
            .selection
            .checks
            .push(["main".into(), "links".into()]);
        checked.checks.push(Check {
            checker: ["checker".into(), "links".into()],
            id: "links".into(),
            observation: Some(Observation {
                path: "native-observation.json".into(),
                pointer: "/result".into(),
            }),
            outcome: "passed".into(),
            stage: "main".into(),
        });
        let mut bodies = site_bodies()?;
        for (observation, accepted) in [
            (&br#"{"result":"passed"}"#[..], true),
            (br#"{"result":{"outcome":"passed","links":3}}"#, true),
            (br#"{"result":{}}"#, false),
            (br#"{"result":{"outcome":"failed"}}"#, false),
            (br#"{"result":true}"#, false),
        ] {
            bodies.insert("native-observation.json".into(), observation.to_vec());
            let members = site(&bodies);
            if accepted {
                writer.write(
                    &dest,
                    record,
                    &bound_bodies(&checked, &members, &bodies)?,
                    &members,
                    |m| Ok(Cursor::new(bodies.get(m.path).cloned().unwrap_or_default())),
                )?;
                Archive::open(Cursor::new(package(
                    record,
                    &bound_bodies(&checked, &members, &bodies)?,
                    &members,
                    &bodies,
                )?))?;
                std::fs::remove_file(&dest)?;
            } else {
                assert_eq!(
                    same_refusal(writer, &dest, record, &checked, &members, &bodies)?,
                    "native result"
                );
            }
        }
        Ok(())
    })
}

fn case_run(inputs: &Inputs, set: &mut serde_json::Value) -> Result<Run, Box<dyn Error>> {
    let rows = set
        .get_mut("members")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("members")?;
    let mut cases = Vec::new();
    for (n, row) in rows.iter_mut().enumerate() {
        let id = if n == 0 { "one" } else { "missing" };
        let fields = row.as_object_mut().ok_or("case row")?;
        fields.entry("id").or_insert(id.into());
        fields.entry("disposition").or_insert("unsupported".into());
        cases.push(if n == 0 {
            serde_json::json!({"id":id,"source":["source","cases/one/source"]})
        } else {
            serde_json::json!({"id":id})
        });
    }
    let mut run = bare_run(
        inputs,
        "regen.measure-set",
        Some(vec![["cases".into(), serde_json::to_string(&cases)?]]),
    );
    run.bindings.push(Binding::new(
        inputs,
        "source".into(),
        "cases/one/source".into(),
        Some(2),
        sha256(b"{}"),
    ));
    Ok(run)
}
/// A measurement set counts its cases and names each case's metrics digest.
#[test]
fn the_writer_refuses_each_case_population_the_reader_refuses() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let record = Record::new(inputs, &producer, "regen.measure-set", &[], &[]);
        let metrics: &[u8] = br#"{"id":"one","disposition":"unsupported"}"#;
        let mut bodies = Bodies::new();
        bodies.insert("case/0/main/regen-metrics.json".into(), metrics.to_vec());
        for (mut set, reason) in [
            (
                serde_json::json!({"members":[{"record_sha256":sha256(metrics)}],"population":{"cases":2}}),
                Some("measurement case population mismatch"),
            ),
            (
                serde_json::json!({"members":[{"record_sha256":sha256(b"other")}],"population":{"cases":1}}),
                Some("case metrics role or digest mismatch"),
            ),
            (
                serde_json::json!({"members":[{"record_sha256":sha256(metrics)}],"population":{"cases":1}}),
                None,
            ),
            // A measured case without its record's digest is not left uncompared.
            (
                serde_json::json!({"members":[{"disposition":"completed"}],"population":{"cases":1}}),
                Some("measurement case population mismatch"),
            ),
            (
                serde_json::json!({"members":[{"record_sha256":null,"disposition":"completed"}],"population":{"cases":1}}),
                Some("measurement case population mismatch"),
            ),
            // An unread case names no digest and has no stage; any other member without one is refused.
            (
                serde_json::json!({"members":[{"record_sha256":sha256(metrics)},{"record_sha256":null,"disposition":"completed"}],"population":{"cases":2}}),
                Some("a set member without a record digest is an unread case with no metrics"),
            ),
            (
                serde_json::json!({"members":[{"record_sha256":sha256(metrics)},{"record_sha256":7,"disposition":"dependency_incomplete"}],"population":{"cases":2}}),
                Some("a set member without a record digest is an unread case with no metrics"),
            ),
            (
                serde_json::json!({"members":[{"record_sha256":sha256(metrics)},{"record_sha256":null,"disposition":"dependency_incomplete"}],"population":{"cases":2}}),
                None,
            ),
            (
                serde_json::json!({"members":[{"record_sha256":sha256(metrics),"disposition":"dependency_incomplete"}],"population":{"cases":1}}),
                Some("attempted case selection, row and retained metrics disagree"),
            ),
            (
                serde_json::json!({"members":[{"record_sha256":sha256(metrics),"disposition":"completed"}],"population":{"cases":1}}),
                Some("attempted case selection, row and retained metrics disagree"),
            ),
            (
                serde_json::json!({"members":[{"id":"other","record_sha256":sha256(metrics)}],"population":{"cases":1}}),
                Some("case selection and row identifiers differ"),
            ),
        ] {
            let run = case_run(inputs, &mut set)?;
            bodies.insert("regen-metrics-set.json".into(), serde_json::to_vec(&set)?);
            let members = vec![
                member("case/0/main/regen-metrics.json", "member-metrics", &bodies),
                member("regen-metrics-set.json", "metrics-set", &bodies),
                RUN,
            ];
            if let Some(reason) = reason {
                assert_eq!(
                    same_refusal(writer, &dest, record, &run, &members, &bodies)?,
                    reason
                );
            } else {
                writer.write(
                    &dest,
                    record,
                    &bound_bodies(&run, &members, &bodies)?,
                    &members,
                    |m| Ok(Cursor::new(bodies.get(m.path).cloned().unwrap_or_default())),
                )?;
                Archive::open(std::fs::File::open(&dest)?)?;
                std::fs::remove_file(&dest)?;
            }
        }
        Ok(())
    })
}

/// Every retained member is compared with a binding of its role in its stage: a member whose
/// role the run binds nowhere in that stage is refused by both sides, not admitted unchecked.
#[test]
fn a_retained_member_whose_role_is_unbound_in_its_stage_is_refused() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let metrics: &[u8] = b"{\"metrics\":[]}";
        let mut bodies = Bodies::new();
        bodies.insert("regen-metrics.json".into(), metrics.to_vec());
        let members = vec![member("regen-metrics.json", "metrics", &bodies), RUN];
        let record = Record::new(inputs, &producer, "regen.measure", &[], &[]);
        let unbound = bare_run(inputs, "regen.measure", None);
        // The same role bound only in another stage does not bind it here.
        let mut elsewhere = bare_run(inputs, "regen.measure", None);
        elsewhere.bindings.push(Binding::new(
            inputs,
            "metrics".into(),
            "forward/regen-metrics.json".into(),
            Some(metrics.len() as u64),
            sha256(metrics),
        ));
        for run in [&unbound, &elsewhere] {
            let written = writer
                .write(&dest, record, run, &members, |m| {
                    Ok(Cursor::new(bodies.get(m.path).cloned().unwrap_or_default()))
                })
                .err()
                .ok_or("the writer accepted an unbound member")?;
            let read = Archive::open(Cursor::new(package(record, run, &members, &bodies)?))
                .err()
                .ok_or("the reader accepted an unbound member")?;
            assert_eq!(
                (written.code, written.message.as_str()),
                (
                    read.code,
                    "retained metrics regen-metrics.json has no binding of its role in its stage"
                )
            );
            assert_eq!(read.message, written.message);
            assert!(!dest.exists());
        }
        let mut bound = bare_run(inputs, "regen.measure", None);
        bound.bindings.push(Binding::new(
            inputs,
            "metrics".into(),
            "regen-metrics.json".into(),
            Some(metrics.len() as u64),
            sha256(metrics),
        ));
        writer.write(&dest, record, &bound, &members, |m| {
            Ok(Cursor::new(bodies.get(m.path).cloned().unwrap_or_default()))
        })?;
        Archive::open(std::fs::File::open(&dest)?)?;
        Ok(())
    })
}

/// Writer and reader admit by the same control charges: a run at the largest size the bounded
/// capacity's working memory admits is written and opens; one byte more is refused by both,
/// with the same message, before the writer writes a byte of the archive. The controls are
/// large but compress well, far below the compressed report limit.
#[test]
fn writer_and_reader_admit_controls_by_the_same_charges() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let digest = sha256(b"x");
        let make = |n: usize, pad: usize| {
            let mut run = bare_run(inputs, "regen.capabilities", None);
            run.bindings = (0..n)
                .map(|i| {
                    Binding::new(
                        inputs,
                        "source".into(),
                        format!("k{i:07}"),
                        Some(1),
                        digest.clone(),
                    )
                })
                .chain(std::iter::once(Binding::new(
                    inputs,
                    "source".into(),
                    "z".repeat(pad),
                    Some(1),
                    digest.clone(),
                )))
                .collect();
            run
        };
        let size = |run: &Run| serde_json::to_vec(run).map(|v| v.len() as u64);
        let record = Record::new(inputs, &producer, "regen.capabilities", &[], &[]);
        let manifest = |run_bytes: u64| {
            serde_json::to_vec(&serde_json::json!({"evidence":"complete","format":"regen.run-evidence/1","inputs":[],
                "members":[{"bytes":run_bytes,"path":"run.json","role":"run","sha256":"0".repeat(64),"stage":"main"}],
                "operation":"regen.capabilities","outputs":[],"producer":producer}))
            .map(|v| v.len() as u64)
        };
        // Two raw entries, manifest.json and run.json: 4 MiB + 2 * 256 + 21 name bytes.
        let base = 4 * 1024 * 1024 + 2 * 256 + 21;
        let limit = 256 * 1024 * 1024;
        let estimate = (limit - base) / 12 - manifest(10_000_000)?;
        let target = (limit - base) / 12 - manifest(estimate)?;
        let empty = size(&make(0, 1))?;
        let each = size(&make(1, 1))? - empty;
        let n = usize::try_from((target - empty) / each)? - 1;
        let pad = usize::try_from(target - size(&make(n, 1))?)? + 1;
        let at_limit = make(n, pad);
        assert_eq!(size(&at_limit)?, target);
        assert!(base + 12 * (target + manifest(target)?) <= limit);
        writer.write(&dest, record, &at_limit, &[RUN], |_| Ok(std::io::empty()))?;
        Archive::open(std::fs::File::open(&dest)?)?;
        std::fs::remove_file(&dest)?;
        let over = make(n, pad + 1);
        assert_eq!(size(&over)?, target + 1);
        let message = same_refusal(writer, &dest, record, &over, &[RUN], &Bodies::new())?;
        assert!(message.contains("control working memory"), "{message}");
        Ok(())
    })
}

/// A report the operation does not admit at that stage is refused before any payload is read:
/// a measurement set on a build, whose own counts would otherwise agree.
#[test]
fn a_report_of_another_operation_is_refused() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let run = bare_run(inputs, "regen.build", None);
        let record = Record::new(inputs, &producer, "regen.build", &[], &[]);
        let mut bodies = Bodies::new();
        bodies.insert(
            "regen-metrics-set.json".into(),
            br#"{"members":[],"population":{"cases":0}}"#.to_vec(),
        );
        let members = vec![
            member("regen-metrics-set.json", "metrics-set", &bodies),
            RUN,
        ];
        let reason = same_refusal(writer, &dest, record, &run, &members, &bodies)?;
        assert_eq!(
            reason,
            "a metrics-set report does not belong to this operation and variant at stage main"
        );
        // The same report belongs to a measurement set, and is admitted there.
        let set = bare_run(
            inputs,
            "regen.measure-set",
            Some(vec![["cases".into(), "[]".into()]]),
        );
        let set_record = Record::new(inputs, &producer, "regen.measure-set", &[], &[]);
        writer.write(
            &dest,
            set_record,
            &bound_bodies(&set, &members, &bodies)?,
            &members,
            |m| Ok(Cursor::new(bodies.get(m.path).cloned().unwrap_or_default())),
        )?;
        Archive::open(std::fs::File::open(&dest)?)?;
        Ok(())
    })
}

/// The options that select a site or serve variant are present and among their listed values:
/// an unlisted or missing command, an unlisted kind for a project run or a preview, and a
/// missing required kind are refused by both sides.
#[test]
fn an_unlisted_variant_option_is_refused() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        for (operation, options) in [
            ("regen.site", vec![["command", "\"bogus\""]]),
            ("regen.serve", vec![["command", "\"bogus\""]]),
            (
                "regen.site",
                vec![["command", "\"run\""], ["kind", "\"bogus\""]],
            ),
            (
                "regen.serve",
                vec![["command", "\"preview\""], ["kind", "\"bogus\""]],
            ),
            ("regen.site", vec![]),
            ("regen.serve", vec![]),
            ("regen.site", vec![["command", "\"run\""]]),
            ("regen.serve", vec![["command", "\"preview\""]]),
        ] {
            let options: Vec<[String; 2]> = options
                .iter()
                .map(|[k, v]| [(*k).to_owned(), (*v).to_owned()])
                .collect();
            let run = bare_run(inputs, operation, (!options.is_empty()).then_some(options));
            let record = Record::new(inputs, &producer, operation, &[], &[]);
            let reason = same_refusal(writer, &dest, record, &run, &[RUN], &Bodies::new())?;
            assert_eq!(
                reason,
                "supply the effective command and its applicable project kind"
            );
        }
        Ok(())
    })
}

/// A document a check's pointer is followed into is read strictly: the pinned receipt with
/// the followed name repeated, both times with the passing value, and only its manifest row
/// updated, is refused by both sides.
#[test]
fn a_followed_observation_with_a_repeated_name_is_refused() -> Test {
    with_fixture(|writer, dir, record, run, members, bodies| {
        let dest = dir.join("regen-evidence.zip");
        let pair: &[u8] =
            br#""format_validity":"actual_inputs_and_outputs_checked_by_registered_parser""#;
        let receipt = bodies.get("native-observation.json").ok_or("receipt")?;
        let at = receipt
            .windows(pair.len())
            .position(|w| w == pair)
            .ok_or("followed name")?;
        let mut repeated = receipt.get(..at + pair.len()).ok_or("head")?.to_vec();
        repeated.push(b',');
        repeated.extend_from_slice(receipt.get(at..).ok_or("tail")?);
        let len = repeated.len() as u64;
        let mut changed = bodies.clone();
        changed.insert("native-observation.json".into(), repeated);
        let resized: Vec<_> = members
            .iter()
            .map(|m| Member {
                bytes: if m.path == "native-observation.json" {
                    Some(len)
                } else {
                    m.bytes
                },
                ..*m
            })
            .collect();
        let reason = same_refusal(writer, &dest, record, &run, &resized, &changed)?;
        assert!(
            reason.starts_with("repeated object name in a followed native observation"),
            "{reason}"
        );
        Ok(())
    })
}

/// Whatever the writer writes, unpack accepts: a component of 255 bytes, member paths of 32
/// components and a record with exactly 262,144 directories are written, opened and unpacked;
/// one byte, one component or one directory more is refused by the writer.
#[test]
fn the_writer_keeps_the_unpack_limits() -> Test {
    use regen_core::evidence::read::{UNPACK_DEPTH, UNPACK_DIRECTORIES};
    let chain = |top: usize, n: u64| {
        std::iter::once(format!("t{top:05}"))
            .chain((1..n).map(|i| i.to_string()))
            .collect::<Vec<_>>()
            .join("/")
    };
    let per = UNPACK_DEPTH - 1;
    let full = usize::try_from(UNPACK_DIRECTORIES / per)?;
    let rest = UNPACK_DIRECTORIES % per;
    let mut wide: Vec<_> = (0..full).map(|t| chain(t, UNPACK_DEPTH)).collect();
    wide.push(chain(full, rest + 1));
    let mut wider = wide.clone();
    wider.push(chain(full + 1, 2));
    let component = |n: usize| format!("t/{}", "x".repeat(n));
    for (paths, refusal) in [
        (vec![component(255)], None),
        (vec![component(256)], Some("member path component")),
        (vec![chain(0, UNPACK_DEPTH)], None),
        (vec![chain(0, UNPACK_DEPTH + 1)], Some("member path depth")),
        (wide, None),
        (wider, Some("member directories")),
    ] {
        with_complete(|writer, inputs| {
            let dir = Tmp::new()?;
            let dest = dir.0.join("record.zip");
            let producer = producer();
            let run = bare_run(inputs, "regen.build", None);
            let record = Record::new(inputs, &producer, "regen.build", &[], &[]);
            let bodies: Bodies = paths.iter().map(|p| (p.clone(), Vec::new())).collect();
            let mut members = vec![RUN];
            members.extend(paths.iter().map(|p| member(p, "primary", &bodies)));
            let run = bound_bodies(&run, &members, &bodies)?;
            let written = writer.write(&dest, record, &run, &members, |_| {
                Ok(Cursor::new(Vec::new()))
            });
            if let Some(what) = refusal {
                let e = written.err().ok_or("the writer accepted the layout")?;
                assert_eq!(e.code, "limit_exceeded");
                assert!(e.message.contains(what), "{}", e.message);
                assert!(!dest.exists());
            } else {
                written?;
                let mut archive = Archive::open(std::fs::File::open(&dest)?)?;
                #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
                {
                    let out = dir.0.join("unpacked");
                    archive.unpack(&out)?;
                    assert!(out.join(paths.last().ok_or("path")?).is_file());
                }
                #[cfg(not(any(
                    target_os = "linux",
                    target_os = "android",
                    target_vendor = "apple"
                )))]
                let _ = &mut archive;
            }
            Ok(())
        })?;
    }
    Ok(())
}

const COMPACT: [(&str, &str, &[u8]); 4] = [
    (
        "format-source-units.json",
        "source-unit-table",
        include_bytes!("../../contracts/fixtures/compact/example.source-units.json"),
    ),
    (
        "format-output-units.json",
        "output-unit-table",
        include_bytes!("../../contracts/fixtures/compact/example.output-units.json"),
    ),
    (
        "format-dispositions.json",
        "dispositions",
        include_bytes!("../../contracts/fixtures/compact/example.dispositions.json"),
    ),
    (
        "format-provenance.json",
        "provenance",
        include_bytes!("../../contracts/fixtures/compact/example.provenance.json"),
    ),
];
/// A record of another writer with a 256-byte path component opens and reads, and unpack
/// refuses it before it creates anything in the parent.
#[test]
fn unpack_refuses_a_component_over_255_bytes_from_another_writer() -> Test {
    with_complete(|_, inputs| {
        let dir = Tmp::new()?;
        let producer = producer();
        let run = bare_run(inputs, "regen.build", None);
        let record = Record::new(inputs, &producer, "regen.build", &[], &[]);
        let path = format!("t/{}", "x".repeat(256));
        let mut bodies = Bodies::new();
        bodies.insert(path.clone(), b"x".to_vec());
        let members = vec![RUN, member(&path, "primary", &bodies)];
        let run = bound_bodies(&run, &members, &bodies)?;
        let mut archive = Archive::open(Cursor::new(package(record, &run, &members, &bodies)?))?;
        let mut read = Vec::new();
        archive.read(&path, &mut read)?;
        assert_eq!(read, b"x");
        #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
        {
            let parent = dir.0.join("parent");
            std::fs::create_dir(&parent)?;
            let e = archive
                .unpack(&parent.join("out"))
                .err()
                .ok_or("unpack accepted the component")?;
            assert_eq!(e.code, "limit_exceeded");
            assert!(e.message.contains("unpack path component"), "{}", e.message);
            assert_eq!(std::fs::read_dir(&parent)?.count(), 0);
        }
        #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
        let _ = (&dir, &mut archive);
        Ok(())
    })
}

/// The role `manifest` belongs to the unlisted `manifest.json` alone: a listed row with that
/// role is refused by both sides.
#[test]
fn a_listed_row_may_not_use_the_role_manifest() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let run = bare_run(inputs, "regen.build", None);
        let record = Record::new(inputs, &producer, "regen.build", &[], &[]);
        let mut bodies = Bodies::new();
        bodies.insert("other.json".into(), b"{}".to_vec());
        let members = vec![member("other.json", "manifest", &bodies), RUN];
        assert_eq!(
            same_refusal(writer, &dest, record, &run, &members, &bodies)?,
            "the role manifest belongs to the unlisted manifest.json"
        );
        Ok(())
    })
}

/// The frozen compact conversion as a measurement in bare `main`: its source and product
/// bound as its provenance names them, the product under `copies` primary keys of the same
/// length and digest, and the invocation.
fn measurement(inputs: &Inputs, copies: usize) -> Result<Run, Box<dyn Error>> {
    let provenance: serde_json::Value = serde_json::from_slice(COMPACT[3].2)?;
    let text = |at: &str| {
        provenance
            .pointer(at)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or(at.to_owned())
    };
    let mut run = bare_run(inputs, "regen.measure", None);
    for at in ["/3/0", "/4/0"] {
        let bytes = provenance
            .pointer(&format!("{at}/bytes"))
            .and_then(serde_json::Value::as_u64);
        let (role, id, digest) = (
            text(&format!("{at}/role"))?,
            text(&format!("{at}/id"))?,
            text(&format!("{at}/sha256"))?,
        );
        let keys = if role == "primary" { copies } else { 1 };
        for n in 0..keys {
            let key = if n == 0 {
                id.clone()
            } else {
                format!("{id}-{n}")
            };
            run.bindings.push(Binding::new(
                inputs,
                role.clone(),
                key,
                bytes,
                digest.clone(),
            ));
        }
    }
    run.bindings.push(Binding::new(
        inputs,
        "invocation".into(),
        "serialize".into(),
        None,
        text("/2")?,
    ));
    run.bindings
        .sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
    Ok(run)
}

/// A measurement stage's converted output has exactly one `primary` binding row in its stage,
/// and it is at the destination its stage's format receipt states: the frozen compact
/// conversion as a measurement, with its product bound once but no receipt that names where the
/// evaluation wrote it, is refused by both sides for its destination; with a second primary key
/// of identical length and digest, both sides refuse it for the binding first.
#[test]
fn a_converted_output_needs_exactly_one_primary_binding_row() -> Test {
    let product: &[u8] =
        include_bytes!("../../../../examples/transformations/expected/mapping.toml");
    let mut bodies = Bodies::new();
    for (path, _, body) in COMPACT {
        bodies.insert(path.into(), body.to_vec());
    }
    bodies.insert("format-inventory.json".into(), b"{}".to_vec());
    bodies.insert("regen-metrics.json".into(), b"{}".to_vec());
    bodies.insert("result.toml".into(), product.to_vec());
    let mut members: Vec<_> = COMPACT
        .iter()
        .map(|(path, role, _)| member(path, role, &bodies))
        .collect();
    members.extend([
        member("format-inventory.json", "output-inventory", &bodies),
        member("regen-metrics.json", "metrics", &bodies),
        member("result.toml", "converted-output", &bodies),
        RUN,
    ]);
    members.sort_by_key(|m| (m.stage, m.path));
    for copies in [1, 2] {
        with_complete(|writer, inputs| {
            let dir = Tmp::new()?;
            let dest = dir.0.join("record.zip");
            let producer = producer();
            let run = measurement(inputs, copies)?;
            let record = Record::new(inputs, &producer, "regen.measure", &[], &[]);
            assert_eq!(
                same_refusal(writer, &dest, record, &run, &members, &bodies)?,
                if copies == 1 {
                    "a converted output is not at its stage's native destination"
                } else {
                    "a converted output needs exactly one primary binding in its stage"
                }
            );
            Ok(())
        })?;
    }
    Ok(())
}

/// A followed document is the literal one: the pinned receipt carried only as the string of
/// the library's private raw-value key, which a generic reading would parse again, is refused
/// by both sides, also with the key escaped, and so is the private number key.
#[test]
fn a_followed_observation_with_a_reserved_serde_key_is_refused() -> Test {
    for key in [
        "$serde_json::private::RawValue",
        "\\u0024serde_json::private::RawValue",
        "$serde_json::private::Number",
    ] {
        with_fixture(|writer, dir, record, run, members, bodies| {
            let dest = dir.join("regen-evidence.zip");
            let receipt = bodies.get("native-observation.json").ok_or("receipt")?;
            let wrapped = format!(
                "{{\"{key}\":{}}}",
                serde_json::to_string(std::str::from_utf8(receipt)?)?
            )
            .into_bytes();
            let len = wrapped.len() as u64;
            let mut changed = bodies.clone();
            changed.insert("native-observation.json".into(), wrapped);
            let resized: Vec<_> = members
                .iter()
                .map(|m| Member {
                    bytes: if m.path == "native-observation.json" {
                        Some(len)
                    } else {
                        m.bytes
                    },
                    ..*m
                })
                .collect();
            let reason = same_refusal(writer, &dest, record, &run, &resized, &changed)?;
            assert!(
                reason.starts_with(
                    "native-observation uses the reserved serde key $serde_json::private::"
                ),
                "{reason}"
            );
            Ok(())
        })?;
    }
    Ok(())
}

/// A retained member must be the one its stage's own records bind: the pinned conversion's
/// inventory replaced by `{}` with only its manifest row updated is refused by both sides,
/// and so is a product that contradicts the output its manifest binds.
#[test]
fn a_retained_member_must_match_its_stage_binding() -> Test {
    with_fixture(|writer, dir, record, run, members, bodies| {
        let dest = dir.join("regen-evidence.zip");
        let mut substituted = bodies.clone();
        substituted.insert("format-inventory.json".into(), b"{}".to_vec());
        let resized: Vec<_> = members
            .iter()
            .map(|m| Member {
                bytes: if m.path == "format-inventory.json" {
                    Some(2)
                } else {
                    m.bytes
                },
                ..*m
            })
            .collect();
        assert_eq!(
            same_refusal(writer, &dest, record, &run, &resized, &substituted)?,
            "retained output-inventory format-inventory.json differs from its stage's binding"
        );
        Ok(())
    })?;
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let product: &[u8] = b"product";
        let output = [Binding::new(
            inputs,
            "primary".into(),
            "result".into(),
            Some(product.len() as u64),
            sha256(product),
        )];
        let mut run = bare_run(inputs, "regen.build", None);
        run.bindings.push(Binding::new(
            inputs,
            "primary".into(),
            "result".into(),
            Some(product.len() as u64),
            sha256(product),
        ));
        let record = Record::new(inputs, &producer, "regen.build", &[], &output);
        let mut bodies = Bodies::new();
        bodies.insert("result".into(), b"another".to_vec());
        let members = vec![member("result", "primary", &bodies), RUN];
        assert_eq!(
            same_refusal(writer, &dest, record, &run, &members, &bodies)?,
            "retained primary result differs from its stage's binding"
        );
        bodies.insert("result".into(), product.to_vec());
        let members = vec![member("result", "primary", &bodies), RUN];
        writer.write(
            &dest,
            record,
            &bound_bodies(&run, &members, &bodies)?,
            &members,
            |m| Ok(Cursor::new(bodies.get(m.path).cloned().unwrap_or_default())),
        )?;
        Archive::open(std::fs::File::open(&dest)?)?;
        Ok(())
    })
}

/// A format validator's check that points at another receipt node, whose validators do not
/// list it, is refused by the writer and by `open` alike.
#[test]
fn a_validator_check_at_another_node_is_refused() -> Test {
    with_complete(|writer, inputs| {
        let dir = Tmp::new()?;
        let dest = dir.0.join("record.zip");
        let producer = producer();
        let digest = sha256(b"x");
        let nodes: Vec<serde_json::Value> = [0, 1]
            .iter()
            .map(|n| {
                let validators = if *n == 0 {
                    serde_json::json!([{"id": "v0", "role": "format-validator"}])
                } else {
                    serde_json::json!([])
                };
                serde_json::json!({
                    "implementation": {"adapter_id": "a", "version": "1.0.0",
                        "package_sha256": digest, "descriptor_sha256": digest},
                    "format_validity": "actual_inputs_and_outputs_checked_by_registered_parser",
                    "format_validators": validators})
            })
            .collect();
        let receipt = serde_json::json!({
            "plan": {"format": "regen.build-plan/1", "nodes": [
                {"id": "n0", "resources": {"closure_sha256": digest}},
                {"id": "n1", "resources": {"closure_sha256": digest}}]},
            "nodes": nodes,
        });
        let mut bodies = Bodies::new();
        bodies.insert(
            "native-observation.json".into(),
            serde_json::to_vec(&receipt)?,
        );
        let members = vec![
            member("native-observation.json", "native-observation", &bodies),
            RUN,
        ];
        let record = Record::new(inputs, &producer, "regen.build", &[], &[]);
        for (node, accepted) in [(0, true), (1, false)] {
            let mut run = bare_run(inputs, "regen.build", None);
            for (role, key, bytes) in [
                ("descriptor", "a@1.0.0", None),
                ("format-validator", "v0", Some(1)),
                ("implementation", "a@1.0.0", None),
                ("resource-set", "n0", None),
                ("resource-set", "n1", None),
            ] {
                run.bindings.push(Binding::new(
                    inputs,
                    role.into(),
                    key.into(),
                    bytes,
                    digest.clone(),
                ));
            }
            run.selection.checks.push(["main".into(), "v0".into()]);
            run.checks.push(Check {
                checker: ["format-validator".into(), "v0".into()],
                id: "v0".into(),
                observation: Some(Observation {
                    path: "native-observation.json".into(),
                    pointer: format!("/nodes/{node}/format_validity"),
                }),
                outcome: "passed".into(),
                stage: "main".into(),
            });
            if accepted {
                writer.write(
                    &dest,
                    record,
                    &bound_bodies(&run, &members, &bodies)?,
                    &members,
                    |m| Ok(Cursor::new(bodies.get(m.path).cloned().unwrap_or_default())),
                )?;
                Archive::open(std::fs::File::open(&dest)?)?;
                std::fs::remove_file(&dest)?;
            } else {
                assert_eq!(
                    same_refusal(writer, &dest, record, &run, &members, &bodies)?,
                    "native result"
                );
            }
        }
        Ok(())
    })
}
