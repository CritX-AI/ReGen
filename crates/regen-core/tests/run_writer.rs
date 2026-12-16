// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "evidence-zip")]
use regen_core::evidence::{
    Counts, Inputs, Outcomes, Producer, Record, Recording, record_if_requested,
};
mod archive {
    mod generated;
    mod payloads;
    use super::*;
    use regen_core::evidence::{Binding, Check, Complete, Member, Run, Selection};
    use serde::Deserialize;
    use std::{
        collections::BTreeMap,
        fs,
        io::{Cursor, Read},
        path::Path,
        sync::atomic::{AtomicU64, Ordering},
    };
    use zip::ZipArchive;
    type Test = Result<(), Box<dyn std::error::Error>>;
    const SEED: &[u8] = include_bytes!("../../../scripts/fixtures/s-native.zip");
    const PIN: &[u8] = include_bytes!("../contracts/fixtures/run/s.zip");
    #[derive(Deserialize)]
    struct Fields {
        producer: Producer,
        operation: String,
        inputs: Vec<FileBinding>,
        outputs: Vec<FileBinding>,
    }
    #[derive(Deserialize)]
    struct FileBinding {
        role: String,
        key: String,
        bytes: Option<u64>,
        sha256: String,
    }
    fn bindings(inputs: &Inputs, rows: Vec<FileBinding>) -> Vec<Binding> {
        rows.into_iter()
            .map(|b| Binding::new(inputs, b.role, b.key, b.bytes, b.sha256))
            .collect()
    }
    #[derive(Deserialize)]
    struct Controls {
        operation: String,
        selection: Selection,
        bindings: Vec<FileBinding>,
        checks: Vec<Check>,
    }
    fn with_complete(f: impl FnOnce(Complete, &Inputs) -> Test) -> Test {
        record_if_requested(Recording::parse("complete")?, |level, inputs| {
            let Recording::Complete(writer) = level else {
                return Err("wrong level".into());
            };
            f(writer, inputs)
        })
        .ok_or("no level")?
    }
    fn body(data: &[u8], name: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut b = Vec::new();
        ZipArchive::new(Cursor::new(data))?
            .by_name(name)?
            .read_to_end(&mut b)?;
        Ok(b)
    }
    struct Tmp(std::path::PathBuf);
    impl Tmp {
        fn new() -> std::io::Result<Self> {
            static ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "regen-write-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[derive(Deserialize)]
    struct Layout<'a> {
        #[serde(borrow)]
        members: Vec<Member<'a>>,
    }
    fn with_fixture(
        f: impl FnOnce(
            Complete,
            &Path,
            Record<'_>,
            Run,
            Vec<Member<'_>>,
            &BTreeMap<String, Vec<u8>>,
        ) -> Test,
    ) -> Test {
        with_complete(|writer, inputs| {
            let raw = body(PIN, "manifest.json")?;
            let fields: Fields = serde_json::from_slice(&raw)?;
            let layout: Layout<'_> = serde_json::from_slice(&raw)?;
            let c: Controls = serde_json::from_slice(&body(PIN, "run.json")?)?;
            let run = Run::new(
                inputs,
                c.operation,
                c.selection,
                bindings(inputs, c.bindings),
                c.checks,
            );
            let mut bodies = BTreeMap::new();
            for m in &layout.members {
                if m.role != "run" {
                    bodies.insert(m.path.to_owned(), body(SEED, m.path)?);
                }
            }
            let dir = Tmp::new()?;
            f(
                writer,
                &dir.0,
                Record::new(
                    inputs,
                    &fields.producer,
                    &fields.operation,
                    &bindings(inputs, fields.inputs),
                    &bindings(inputs, fields.outputs),
                ),
                run,
                layout.members,
                &bodies,
            )
        })
    }
    #[test]
    fn frozen_native_members_and_summary() -> Test {
        with_fixture(|writer, dir, record, run, members, bodies| {
            let dest = dir.join("regen-evidence.zip");
            writer.write(&dest, record, &run, &members, |m| {
                Ok(Cursor::new(&bodies[m.path]))
            })?;
            assert_eq!(fs::read(dest)?.as_slice(), PIN);
            let excluded = |n| {
                Some(Outcomes {
                    excluded: n,
                    ..Outcomes::default()
                })
            };
            record_if_requested(Recording::parse("summary")?, |level, inputs| -> Test {
                let Recording::Summary(summary) = level else {
                    return Err("wrong level".into());
                };
                let mut counts = Counts::unmeasured(inputs);
                counts.lexical_trivia = excluded(42);
                counts.source_bytes = excluded(1);
                counts.syntax = excluded(11);
                counts.typed_values = Some(Outcomes {
                    mapped: 8,
                    ..Outcomes::default()
                });
                let dest = dir.join("regen-summary.json");
                summary.write(&dest, record, &counts)?;
                assert_eq!(
                    fs::read(dest)?.as_slice(),
                    include_bytes!("../contracts/fixtures/run/s-summary.json")
                );
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let ordinary = dir.join("ordinary");
                    fs::write(&ordinary, [])?;
                    let mode = fs::metadata(ordinary)?.permissions().mode();
                    for companion in ["regen-summary.json", "regen-evidence.zip"] {
                        assert_eq!(
                            fs::metadata(dir.join(companion))?.permissions().mode(),
                            mode
                        );
                    }
                }
                Ok(())
            })
            .ok_or("no summary")??;
            Ok(())
        })
    }
    #[test]
    fn invalid_layout_and_short_source_preserve_previous_generation() -> Test {
        with_fixture(|writer, dir, r, run, members, bodies| {
            let dest = dir.join("out");
            fs::write(&dest, b"previous")?;
            let write = |ms: &[Member<'_>]| {
                writer.write(&dest, r, &run, ms, |m| {
                    Ok(Cursor::new(
                        bodies.get(m.path).map_or(&[][..], Vec::as_slice),
                    ))
                })
            };
            for path in [
                "../escape",
                "FORWARD./x",
                "case/0/main/x",
                "foo/NUL.json",
                "/abs",
                "x//y",
                "manifest.JSON",
                "FORMAT-inventory.json",
                "format-inventory.json/a",
                "run.json",
            ] {
                let mut ms = members.clone();
                ms.first_mut().ok_or("missing fixture member")?.path = path;
                ms.sort_by_key(|m| (m.stage, m.path));
                assert!(write(&ms).is_err(), "{path}");
            }
            let mut ms = members.clone();
            ms.swap(0, 1);
            assert!(write(&ms).is_err());
            ms.remove(0);
            assert!(write(&ms).is_err());
            let mut ms = members.clone();
            ms.first_mut().ok_or("missing fixture member")?.stage = "case/00/main";
            assert!(write(&ms).is_err());
            let mut ms = members.clone();
            let first = ms.first().ok_or("missing fixture member")?;
            let n = first.bytes.ok_or("fixture length")?;
            for declared in [n - 1, n + 1] {
                ms.first_mut().ok_or("missing fixture member")?.bytes = Some(declared);
                let e = write(&ms).err().ok_or("accepted a length mismatch")?;
                assert_eq!(
                    e.disposition,
                    regen_core::contracts::Disposition::InvalidInput
                );
                assert_eq!(e.message, "member length differs from its declared size");
            }
            let mut ms = members.clone();
            ms.first_mut().ok_or("missing fixture member")?.bytes = Some((1 << 31) + 1);
            assert!(write(&ms).is_err());
            assert_eq!(fs::read(dest)?, b"previous");
            assert_eq!(dir.read_dir()?.count(), 1);
            Ok(())
        })
    }
    #[test]
    fn repeated_writes_are_identical_across_short_reads() -> Test {
        with_fixture(|writer, dir, r, mut run, mut members, bodies| {
            struct Short<'a>(&'a [u8], usize);
            impl Read for Short<'_> {
                fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                    let n = self.1.min(out.len());
                    self.0.read(out.split_at_mut(n).0)
                }
            }
            members
                .iter_mut()
                .filter(|m| m.role == "run")
                .for_each(|m| m.bytes = None);
            for origin in ["explicit", "project", "environment"] {
                run.selection.origin = origin.into();
                let dest = dir.join(origin);
                let write =
                    |n| writer.write(&dest, r, &run, &members, |m| Ok(Short(&bodies[m.path], n)));
                write(65536)?;
                let first = fs::read(&dest)?;
                for n in [1, 17, 8191] {
                    write(n)?;
                    assert_eq!(fs::read(&dest)?, first);
                }
            }
            Ok(())
        })
    }
}
