// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_core::capacity::SiteCapacity;
use std::{fs, path::PathBuf};

struct Directory(PathBuf);

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn site_build_admits_a_v2_plan_above_the_legacy_byte_and_page_limits()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let directory = Directory(
        std::env::temp_dir().join(format!("regen-cli-site-build-v2-{}", std::process::id())),
    );
    fs::create_dir(&directory.0)?;
    let root = directory.0.to_str().ok_or("non-UTF-8 test path")?;
    let run = |options: &[&str], sources: &[String]| {
        let mut words = options.iter().map(|s| (*s).into()).collect::<Vec<_>>();
        words.extend(["--root".into(), root.into(), "--json".into()]);
        for binding in sources {
            words.extend(["--source".into(), binding.clone()]);
        }
        execute(&Args::parse(words)?)
    };
    const PAGES: usize = 1025;
    let pages: Vec<_> = (0..PAGES)
        .map(|n| {
            json!({
                "translation_id":format!("p{n}"),"language":"en",
                "slug":if n == 0 { String::new() } else { format!("p{n}") },
                "template":"page.html","data":"data.json"
            })
        })
        .collect();
    let config_bytes = serde_json::to_vec(&json!({
        "format":"regen.site-config/1","site_id":"capacity-test",
        "site":{"title":"Capacity","base_url":"https://example.org","default_language":"en"},
        "languages":[{"code":"en","name":"English","direction":"ltr","data":"data.json"}],
        "pages":pages,"shared":"data.json","assets":[],"mode":"deployed","adapted_origins":[]
    }))?;
    let limits = SiteCapacity::BoundedV2.limits();
    let config = Config::decode(&config_bytes, &limits, &NeverCancel)?;
    let mut controls = Controls::default();
    for (name, role, media, profile_id, kind, bytes) in [
        ("data.json", "site-data", "application/json", "json-rfc8259-unique-utf8", ResourceKind::Data,
            br#"{"title":"Capacity","description":"A page"}"#.as_slice()),
        ("page.html", "template", "text/x-tera", "tera-pinned-renderer", ResourceKind::Template,
            b"<!doctype html><html><head><title>{{ page.title }}</title></head><body><p>Capacity</p></body></html>"),
    ] {
        controls.store(name, kind, CaptureMetadata { id: name, role, media, profile: profile(profile_id)? }, bytes, &limits)?;
    }
    let package_bytes = b"test package identity";
    let package =
        build::PackageIdentity::from_bytes(package_bytes, limits.stream_bytes, &NeverCancel)?;
    let runtime = b"{}";
    fs::write(directory.0.join("package.bin"), package_bytes)?;
    fs::write(directory.0.join("runtime.json"), runtime)?;
    let (descriptor, code) = run(
        &[
            "site-descriptor",
            "--package",
            "package.bin",
            "--capacity",
            "bounded",
        ],
        &[],
    )?;
    assert_eq!(code, 0, "{descriptor}");
    let descriptor_sha256 = descriptor
        .get("descriptor_sha256")
        .and_then(Value::as_str)
        .ok_or("missing site descriptor digest")?;
    let implementation = json!({
        "adapter_id":"regen-site","version":env!("CARGO_PKG_VERSION"),
        "package_sha256":package.sha256(),"descriptor_sha256":descriptor_sha256,
        "runtime_closure":{"sha256":sha256(runtime),"bytes":runtime.len()}
    });
    let baseline = build::json::with_descriptor(&package, |descriptor| {
        build::descriptor_json(descriptor, limits.control_bytes)
    })?;
    fs::write(directory.0.join("descriptor.json"), baseline)?;
    let mut plan = prepare(
        &mut controls,
        &config,
        Cow::Borrowed(&config_bytes),
        &implementation,
        &site::Generation::site(&limits, false),
        (
            regen_core::evidence::Level::resolve(None, None, None)?,
            false,
        ),
        None,
    )?;
    // Match the captured byte length of the release's 16,384-page plan without
    // rendering that workload in the CLI suite. Trailing JSON whitespace still
    // counts against the capture budget and the returned source digest.
    plan.resize(14_612_594, b' ');
    fs::write(directory.0.join("plan.json"), &plan)?;
    let sources = controls
        .blobs
        .iter()
        .enumerate()
        .map(|(i, blob)| {
            let path = format!("source-{i}");
            fs::write(directory.0.join(&path), blob.bytes.as_ref())?;
            Ok(format!("{}={path}", blob.artifact.id()))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let (report, code) = run(
        &[
            "site-build",
            "--plan",
            "plan.json",
            "--package",
            "package.bin",
            "--descriptor",
            "descriptor.json",
            "--runtime-closure",
            "runtime.json",
            "--request",
            "site-build-v2",
            "--output",
            "out",
            "--capacity",
            "bounded",
        ],
        &sources,
    )?;
    assert_eq!(code, 0, "{report}");
    assert_eq!(
        report.get("plan_sha256").and_then(Value::as_str),
        Some(sha256(&plan).as_str()),
    );
    assert_eq!(
        report
            .pointer("/inventory/entries")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(PAGES + 1)
    );
    assert!(
        fs::read_to_string(directory.0.join("out/p1024/index.html"))?.contains("<p>Capacity</p>")
    );
    assert!(directory.0.join("out/sitemap.xml").is_file());
    Ok(())
}

#[test]
fn site_evaluation_routes_remaining_open_streams_and_preserves_named_capacity()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    use regen_core::evidence;

    let directory = Directory(std::env::temp_dir().join(format!(
        "regen-cli-site-remaining-limits-{}",
        std::process::id()
    )));
    fs::create_dir(&directory.0)?;
    let root = directory.0.to_str().ok_or("non-UTF-8 test path")?;
    fs::write(
        directory.0.join("data.json"),
        br#"{"title":"Limits","description":"A page"}"#,
    )?;
    fs::write(
        directory.0.join("page.html"),
        b"<!doctype html><html><head><title>{{ page.title }}</title><link rel=\"stylesheet\" href=\"{{ assets['style.css'] }}\"></head><body><p>Limits</p></body></html>",
    )?;
    fs::write(directory.0.join("style.css"), b"body { color: black; }\n")?;
    fs::write(
        directory.0.join("site.json"),
        serde_json::to_vec(&json!({
            "format": "regen.site-config/1",
            "site_id": "limits-test",
            "site": {"title": "Limits", "base_url": "https://example.org", "default_language": "en"},
            "languages": [{"code": "en", "name": "English", "direction": "ltr", "data": "data.json"}],
            "pages": [{"translation_id": "home", "language": "en", "slug": "", "template": "page.html", "data": "data.json"}],
            "shared": "data.json",
            "assets": [{"resource": "style.css", "destination": "assets/style.css"}],
            "mode": "deployed",
            "adapted_origins": []
        }))?,
    )?;
    fs::write(
        directory.0.join("site-multi.json"),
        serde_json::to_vec(&json!({
            "format": "regen.site-config/1",
            "site_id": "limits-sink-probe",
            "site": {"title": "Limits", "base_url": "https://example.org", "default_language": "en"},
            "languages": [{"code": "en", "name": "English", "direction": "ltr", "data": "data.json"}],
            "pages": [
                {"translation_id": "home", "language": "en", "slug": "", "template": "page.html", "data": "data.json"},
                {"translation_id": "p1", "language": "en", "slug": "p1", "template": "page.html", "data": "data.json"},
                {"translation_id": "p2", "language": "en", "slug": "p2", "template": "page.html", "data": "data.json"},
                {"translation_id": "p3", "language": "en", "slug": "p3", "template": "page.html", "data": "data.json"}
            ],
            "shared": "data.json",
            "assets": [{"resource": "style.css", "destination": "assets/style.css"}],
            "mode": "deployed",
            "adapted_origins": []
        }))?,
    )?;

    let level_none = evidence::Level::resolve(Some("none"), None, None)?;

    // 1. With open_streams == 1 and an asset staged, CopyStage refuses on open_streams;
    //    and once a CopyStage holds the sole stream handle, project_cli::stage (used by
    //    complete-evidence subset restaging) refuses at remaining_limits().open_streams == 0.
    let exhausted = Limits {
        open_streams: 1,
        ..SiteCapacity::BoundedV2.limits()
    };
    let exhausted_args = Args::parse(vec![
        "site".into(),
        "--root".into(),
        root.into(),
        "--config".into(),
        "site.json".into(),
        "--output".into(),
        "out-exhausted".into(),
        "--json".into(),
    ])?;
    let exhausted_err = delivery::run(&exhausted_args, &exhausted, level_none, None)
        .err()
        .ok_or("open_streams=1 with staged asset must fail")?;
    assert_eq!(
        exhausted_err.disposition,
        Disposition::LimitExceeded,
        "{exhausted_err}"
    );
    assert!(
        exhausted_err.message.contains("open_streams"),
        "{exhausted_err}"
    );
    let host = HostRoot::authorize(&directory.0)?;
    let held_stage = host.stage_copies("out-restage-refusal", &exhausted)?;
    let remaining_zero = held_stage.remaining_limits();
    assert_eq!(remaining_zero.open_streams, 0);
    let restage_err = project_cli::stage(
        &[project_cli::File {
            path: "index.html".into(),
            media: "text/html",
            bytes: b"<p>ok</p>",
        }],
        "restage-limit-check",
        &remaining_zero,
    )
    .err()
    .ok_or("project_cli::stage must refuse when CopyStage leaves open_streams == 0")?;
    assert_eq!(
        restage_err.disposition,
        Disposition::LimitExceeded,
        "{restage_err}"
    );
    drop(held_stage);

    // 2. Actual StagingSink open_streams refusals with a real asset staged (style.css),
    //    covering both the copy lock alone (open_streams = 3 -> 2 admitted, 3rd refused)
    //    and copy lock + Linux filesystem sync handle (open_streams = 4 -> 2 admitted on Btrfs).
    let mut probe_bases = vec![std::env::temp_dir()];
    if let Some(extra) = std::env::var_os("REGEN_IDENTITY_TEST_ROOTS") {
        probe_bases.extend(std::env::split_paths(&extra));
    }
    for (base_index, base) in probe_bases.into_iter().enumerate() {
        let probe_dir = Directory(base.join(format!(
            "regen-cli-sink-probe-{base_index}-{}",
            std::process::id()
        )));
        fs::create_dir(&probe_dir.0)?;
        let probe_root = probe_dir.0.to_str().ok_or("non-UTF-8 test path")?;
        for name in ["data.json", "page.html", "style.css", "site-multi.json"] {
            fs::copy(directory.0.join(name), probe_dir.0.join(name))?;
        }
        let probe_host = HostRoot::authorize(&probe_dir.0)?;
        let trusted_fs =
            build::host::trusts_file_identity(&fs::File::open(probe_dir.0.join("style.css"))?);
        for (handles, out_dir) in [(3_u64, "out-probe-3"), (4_u64, "out-probe-4")] {
            let probe_limits = Limits {
                open_streams: handles,
                ..SiteCapacity::BoundedV2.limits()
            };
            let expected_remaining = {
                let check_stage = probe_host.stage_copies("out-budget-check", &probe_limits)?;
                check_stage.remaining_limits().open_streams
            };
            if handles == 3 {
                assert_eq!(expected_remaining, 2);
            } else if cfg!(target_os = "linux") && trusted_fs {
                // On supported Linux Btrfs, open_streams >= 4 retains both the copy lock
                // and the filesystem sync handle (4 - 2 = 2).
                assert_eq!(expected_remaining, 2);
            } else {
                assert_eq!(expected_remaining, 3);
            }
            let probe_args = Args::parse(vec![
                "site".into(),
                "--root".into(),
                probe_root.into(),
                "--config".into(),
                "site-multi.json".into(),
                "--output".into(),
                out_dir.into(),
                "--json".into(),
            ])?;
            conformance::reset_observed_open_streams();
            conformance::set_probe_sink_open_streams(true);
            let probe_result = delivery::run(&probe_args, &probe_limits, level_none, None);
            conformance::set_probe_sink_open_streams(false);
            assert_eq!(
                conformance::observed_open_streams(),
                Some(expected_remaining),
                "open_streams={handles} must report remaining {expected_remaining}"
            );
            assert_eq!(
                conformance::sink_admitted_streams(),
                Some(expected_remaining),
                "StagingSink must admit exactly {expected_remaining} concurrent streams and refuse the next at open_streams={handles}"
            );
            match probe_result {
                Err(err) => {
                    assert_eq!(err.disposition, Disposition::LimitExceeded, "{err}");
                }
                Ok((reply, code)) => {
                    assert_ne!(code, 0, "probe should fail at StagingSink: {reply}");
                    assert_eq!(
                        reply.get("disposition").and_then(Value::as_str),
                        Some("limit_exceeded"),
                        "{reply}"
                    );
                }
            }
        }
    }

    // Normal sequential build at tight open_streams == 3 with staged asset still succeeds.
    let tight = Limits {
        open_streams: 3,
        ..SiteCapacity::BoundedV2.limits()
    };
    let tight_args = Args::parse(vec![
        "site".into(),
        "--root".into(),
        root.into(),
        "--config".into(),
        "site.json".into(),
        "--output".into(),
        "out-tight".into(),
        "--json".into(),
    ])?;
    conformance::reset_observed_open_streams();
    let (tight_reply, tight_code) = delivery::run(&tight_args, &tight, level_none, None)?;
    assert_eq!(tight_code, 0, "{tight_reply}");
    assert_eq!(
        conformance::observed_open_streams(),
        Some(2),
        "tight open_streams=3 must reach SiteProvider/StagingSink reduced by the held lock"
    );

    // 3 & 4. Check BOTH named capacities (bounded/2 and large/2) in --evidence summary
    //        and --evidence complete JSON replies AND inside the complete archive's run.json.
    let level_summary = evidence::Level::resolve(Some("summary"), None, None)?;
    #[cfg(feature = "evidence-zip")]
    let level_complete = evidence::Level::resolve(Some("complete"), None, None)?;
    for (capacity, expected_id, expected_name) in [
        (
            SiteCapacity::BoundedV2,
            "regen.site-capacity.bounded/2",
            "bounded",
        ),
        (
            SiteCapacity::LargeV2,
            "regen.site-capacity.large/2",
            "large",
        ),
    ] {
        let cap_limits = capacity.limits();
        let summary_out = format!("out-summary-{expected_name}");
        let summary_args = Args::parse(vec![
            "site".into(),
            "--root".into(),
            root.into(),
            "--config".into(),
            "site.json".into(),
            "--output".into(),
            summary_out.clone(),
            "--evidence".into(),
            "summary".into(),
            "--json".into(),
        ])?;
        conformance::reset_observed_open_streams();
        let (summary_reply, summary_code) =
            delivery::run(&summary_args, &cap_limits, level_summary, None)?;
        assert_eq!(summary_code, 0, "{summary_reply}");
        let observed =
            conformance::observed_open_streams().ok_or("missing observed open_streams")?;
        assert!(
            observed < cap_limits.open_streams,
            "expected reduced open_streams < {}, observed {observed}",
            cap_limits.open_streams
        );
        assert_eq!(
            summary_reply
                .pointer("/convenience/capacity")
                .and_then(Value::as_str),
            Some(expected_id)
        );
        let summary_bytes = fs::read(
            directory
                .0
                .join(format!(".regen/runs/{summary_out}/regen-summary.json")),
        )?;
        assert_eq!(evidence::Summary::operation(&summary_bytes)?, "regen.site");

        #[cfg(feature = "evidence-zip")]
        {
            let complete_out = format!("out-complete-{expected_name}");
            let complete_args = Args::parse(vec![
                "site".into(),
                "--root".into(),
                root.into(),
                "--config".into(),
                "site.json".into(),
                "--output".into(),
                complete_out.clone(),
                "--evidence".into(),
                "complete".into(),
                "--json".into(),
            ])?;
            conformance::reset_observed_open_streams();
            let (complete_reply, complete_code) =
                delivery::run(&complete_args, &cap_limits, level_complete, None)?;
            assert_eq!(complete_code, 0, "{complete_reply}");
            let observed =
                conformance::observed_open_streams().ok_or("missing observed open_streams")?;
            assert!(observed < cap_limits.open_streams);
            assert_eq!(
                complete_reply
                    .pointer("/convenience/capacity")
                    .and_then(Value::as_str),
                Some(expected_id)
            );
            let archive_path = directory
                .0
                .join(format!(".regen/runs/{complete_out}/regen-evidence.zip"));
            assert!(archive_path.is_file());
            let mut archive =
                evidence::read::Archive::open(io::BufReader::new(fs::File::open(&archive_path)?))?;
            let mut run_bytes = Vec::new();
            archive.read("run.json", &mut run_bytes)?;
            let run_doc: Value = serde_json::from_slice(&run_bytes)?;
            assert_eq!(
                run_doc
                    .pointer("/selection/capacity")
                    .and_then(Value::as_str),
                Some(expected_name),
                "complete archive run.json must record archive capacity {expected_name}: {run_doc}"
            );
            assert_eq!(
                run_doc
                    .pointer("/selection/site_capacity")
                    .and_then(Value::as_str),
                Some(expected_id),
                "complete archive run.json must record versioned site_capacity {expected_id}: {run_doc}"
            );
        }
    }

    // 5. Preview path also routes copier.remaining_limits() into SiteProvider/StagingSink.
    #[cfg(feature = "watch")]
    {
        let preview_args = Args::parse(vec![
            "site".into(),
            "--root".into(),
            root.into(),
            "--config".into(),
            "site.json".into(),
            "--output".into(),
            "out-preview".into(),
            "--ticks".into(),
            "1".into(),
            "--json".into(),
        ])?;
        conformance::reset_observed_open_streams();
        let (preview_reply, preview_code) = watch_cli::enabled::run(&preview_args, &tight, None)?;
        assert_eq!(preview_code, 0, "{preview_reply}");
        assert_eq!(
            conformance::observed_open_streams(),
            Some(2),
            "preview must pass copier.remaining_limits() into SiteProvider/StagingSink"
        );
    }
    Ok(())
}
