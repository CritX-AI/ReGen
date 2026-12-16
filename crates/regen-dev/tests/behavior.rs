// SPDX-License-Identifier: Apache-2.0
use regen_build::{
    AcceptedGeneration, DeclarationStorage, StagingSink,
    host::{HostRoot, InstallHooks, InstallPoint},
};
use regen_core::{
    BindingStorage, Cancellation, Error, NeverCancel, OutputSink, Result, contracts::Limits,
};
use regen_dev::{
    Generation, Installation, Mode, Outcome, Route, View,
    directory::DirectoryPublisher,
    validate_route,
    watch::{Builder, Cancel, CapturedSource, MemoryPublisher, Publisher, Sources, Watch},
};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

type FixtureResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "regen-dev-behavior-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn setup(&self) {
        fs::write(self.0.join("source.txt"), b"first").unwrap();
        fs::create_dir(self.0.join("installed")).unwrap();
    }
    fn host(&self) -> Arc<HostRoot> {
        Arc::new(HostRoot::authorize(&self.0).unwrap())
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn routes() -> Vec<Route> {
    vec![Route {
        artifact_id: "page".into(),
        path: "index.html".into(),
        destination: "index.html".into(),
    }]
}
fn accepted(bytes: &[u8], id: &str) -> AcceptedGeneration {
    let limits = Limits::bounded();
    let declarations = [DeclarationStorage::new(
        "page",
        "primary",
        "text/html",
        BindingStorage::new(
            "asset-inventory-and-opaque-copy",
            "1.0.0",
            regen_build::PROFILES_SHA256,
        )
        .unwrap(),
        4096,
    )
    .unwrap()];
    let mut sink = StagingSink::new(&declarations, &limits).unwrap();
    declarations[0].with_view(|d| {
        let stream = sink.begin(d).unwrap();
        sink.write(stream, bytes).unwrap();
        sink.end(stream).unwrap();
    });
    sink.finish(id).unwrap()
}
fn build_source(
    sources: &[CapturedSource],
    id: &str,
) -> Result<regen_dev::watch::Built, regen_build::EvaluationFailure> {
    let source = sources
        .first()
        .ok_or_else(|| Error::invalid("fixture", "missing captured source"))?;
    Ok(regen_dev::watch::Built {
        generation: accepted(&source.bytes, id),
        provider_diagnostics: regen_build::ProviderDiagnostics::default(),
    })
}
struct CopyBuilder {
    calls: usize,
    fail: bool,
}
impl Builder for CopyBuilder {
    fn build(
        &mut self,
        sources: &[CapturedSource],
        id: &str,
        _: &dyn Cancellation,
    ) -> std::result::Result<regen_dev::watch::Built, regen_build::EvaluationFailure> {
        self.calls += 1;
        if self.fail {
            return Err(
                Error::invalid("fixture", "PRIVATE source path must not be disclosed").into(),
            );
        }
        build_source(sources, id)
    }
}
fn watch(t: &Temp, view: View) -> Watch {
    Watch::new(
        view,
        t.host(),
        Sources {
            paths: vec!["source.txt".into()],
            maximum_bytes: 4096,
        },
        routes(),
        "installed",
        Duration::from_millis(25),
        Limits::bounded(),
    )
    .unwrap()
}
#[test]
fn real_install_then_failure_preserves_truthful_last_good_and_no_effect_routes() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    let mut watch = watch(&t, view.clone());
    let mut builder = CopyBuilder {
        calls: 0,
        fail: false,
    };
    let mut publisher = MemoryPublisher;
    assert!(
        watch
            .tick(&mut builder, &mut publisher, &Cancel::default())
            .unwrap()
            .changed
    );
    let good = view.status().unwrap();
    assert_eq!(good.latest_attempt, Outcome::Installed);
    assert_eq!(good.attempt_sequence, 1);
    assert_eq!(good.event_sequence, 2);
    let entry = good.last_installed.unwrap().entry;
    assert_eq!(&*view.respond("GET", &entry).unwrap().body, b"first");
    assert!(
        !watch
            .tick(&mut builder, &mut publisher, &Cancel::default())
            .unwrap()
            .changed
    );
    assert_eq!(builder.calls, 1);
    fs::write(t.0.join("source.txt"), b"invalid").unwrap();
    builder.fail = true;
    let failure = watch
        .tick(&mut builder, &mut publisher, &Cancel::default())
        .unwrap_err();
    assert_eq!(failure.error.code, "fixture");
    assert!(failure.error.message.contains("PRIVATE"));
    assert!(
        failure.provider_diagnostics.is_empty(),
        "core-only builder failure inventory"
    );
    let failed = view.status().unwrap();
    assert_eq!(failed.latest_attempt, Outcome::Failed);
    assert_eq!(failed.attempt_sequence, 2);
    assert_eq!(failed.last_installed.unwrap().entry, entry);
    assert_eq!(&*view.respond("GET", &entry).unwrap().body, b"first");
    let public = String::from_utf8(view.status_json().unwrap()).unwrap();
    assert!(!public.contains("PRIVATE"));
    assert!(!public.contains("source.txt"));
    for method in ["POST", "PUT", "PATCH", "DELETE", "OPTIONS", "CONNECT"] {
        for path in ["/__regen/rebuild", "/export", &entry] {
            assert_eq!(view.respond(method, path).unwrap().status, 405);
        }
    }
    assert_eq!(builder.calls, 2);
    for path in [
        "/source.txt",
        "/.env",
        "/index.html",
        "/g/epoch-1/../source.txt",
        "/g/epoch-1/%2e%2e/source.txt",
        "/g/epoch-1/a.map",
    ] {
        assert_ne!(view.respond("GET", path).unwrap().status, 200);
    }
    let head = view.respond("HEAD", &entry).unwrap();
    assert!(head.body.is_empty());
    assert_eq!(head.length, 5);
}
#[test]
fn initial_failure_is_not_an_empty_site() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    let mut watch = watch(&t, view.clone());
    assert!(
        watch
            .tick(
                &mut CopyBuilder {
                    calls: 0,
                    fail: true
                },
                &mut MemoryPublisher,
                &Cancel::default()
            )
            .is_err()
    );
    assert!(view.status().unwrap().last_installed.is_none());
    assert_eq!(
        view.respond("GET", "/g/epoch-1/index.html").unwrap().status,
        503
    );
}
#[test]
fn source_changed_during_build_coalesces_and_never_installs_obsolete_success() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    let mut watch = watch(&t, view.clone());
    struct Change(PathBuf);
    impl Builder for Change {
        fn build(
            &mut self,
            sources: &[CapturedSource],
            id: &str,
            _: &dyn Cancellation,
        ) -> std::result::Result<regen_dev::watch::Built, regen_build::EvaluationFailure> {
            fs::write(&self.0, b"new source")
                .map_err(|error| Error::invalid("fixture", error.to_string()))?;
            build_source(sources, id)
        }
    }
    assert!(
        watch
            .tick(
                &mut Change(t.0.join("source.txt")),
                &mut MemoryPublisher,
                &Cancel::default()
            )
            .unwrap()
            .changed
    );
    assert_eq!(view.status().unwrap().latest_attempt, Outcome::Obsolete);
    assert!(view.status().unwrap().last_installed.is_none());
    assert!(!t.0.join("installed/current").exists());
    assert!(
        watch
            .tick(
                &mut CopyBuilder {
                    calls: 0,
                    fail: false
                },
                &mut MemoryPublisher,
                &Cancel::default()
            )
            .unwrap()
            .changed
    );
    let status = view.status().unwrap();
    assert_eq!(status.attempt_sequence, 2);
    assert_eq!(
        &*view
            .respond("GET", &status.last_installed.unwrap().entry)
            .unwrap()
            .body,
        b"new source"
    );
}
#[test]
fn sampled_change_and_restore_still_invalidates_attempt() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    struct Restore(PathBuf);
    impl Builder for Restore {
        fn build(
            &mut self,
            _: &[CapturedSource],
            id: &str,
            cancellation: &dyn Cancellation,
        ) -> std::result::Result<regen_dev::watch::Built, regen_build::EvaluationFailure> {
            fs::write(&self.0, b"temporary").unwrap();
            for _ in 0..100 {
                if cancellation.is_cancelled() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(cancellation.is_cancelled());
            fs::write(&self.0, b"first").unwrap();
            Ok(regen_dev::watch::Built {
                generation: accepted(b"not publishable", id),
                provider_diagnostics: regen_build::ProviderDiagnostics::default(),
            })
        }
    }
    watch(&t, view.clone())
        .tick(
            &mut Restore(t.0.join("source.txt")),
            &mut MemoryPublisher,
            &Cancel::default(),
        )
        .unwrap();
    assert_eq!(view.status().unwrap().latest_attempt, Outcome::Obsolete);
    assert!(view.status().unwrap().last_installed.is_none());
}
#[test]
fn native_cancellation_during_build_never_publishes() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    let cancel = Cancel::default();
    struct Stop(Cancel);
    impl Builder for Stop {
        fn build(
            &mut self,
            _: &[CapturedSource],
            id: &str,
            _: &dyn Cancellation,
        ) -> std::result::Result<regen_dev::watch::Built, regen_build::EvaluationFailure> {
            self.0.cancel();
            Ok(regen_dev::watch::Built {
                generation: accepted(b"cancelled", id),
                provider_diagnostics: regen_build::ProviderDiagnostics::default(),
            })
        }
    }
    assert!(
        watch(&t, view.clone())
            .tick(&mut Stop(cancel.clone()), &mut MemoryPublisher, &cancel)
            .is_err()
    );
    assert_eq!(view.status().unwrap().latest_attempt, Outcome::Cancelled);
    assert!(view.status().unwrap().last_installed.is_none());
}
#[test]
fn descriptor_commit_failure_retains_last_good_and_emits_no_installed_status() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    let mut watch = watch(&t, view.clone());
    let mut builder = CopyBuilder {
        calls: 0,
        fail: false,
    };
    watch
        .tick(&mut builder, &mut MemoryPublisher, &Cancel::default())
        .unwrap();
    let old = view.status().unwrap().last_installed.unwrap();
    fs::write(t.0.join("source.txt"), b"new").unwrap();
    struct Fail;
    impl Publisher for Fail {
        fn commit(&mut self, s: &regen_dev::Status, _: Option<&Generation>) -> Result<()> {
            if s.latest_attempt == Outcome::Installed {
                Err(Error::invalid("fixture", "commit failed"))
            } else {
                Ok(())
            }
        }
    }
    assert!(
        watch
            .tick(&mut builder, &mut Fail, &Cancel::default())
            .is_err()
    );
    let status = view.status().unwrap();
    assert_eq!(status.latest_attempt, Outcome::Uncertain);
    assert_eq!(
        status.last_installed.unwrap().descriptor_sha256,
        old.descriptor_sha256
    );
    assert_eq!(&*view.respond("GET", &old.entry).unwrap().body, b"first");
    assert_eq!(
        view.respond("GET", "/g/epoch-2/index.html").unwrap().status,
        404
    );
}
#[test]
fn complete_readback_rejects_missing_tampered_inventory_and_uncertain_receipts() {
    let t = Temp::new();
    t.setup();
    let host = t.host();
    let limits = Limits::bounded();
    let generation = accepted(b"complete", "attempt");
    let destinations = vec![("page".into(), "index.html".into())];
    let receipt = host
        .install(&generation, &destinations, "installed/one", &limits)
        .unwrap();
    assert!(
        Generation::admit(
            "one",
            &generation,
            &routes(),
            Installation {
                host: &host,
                output: "installed/one",
                receipt: &receipt
            },
            4096,
            &NeverCancel
        )
        .is_ok()
    );
    fs::write(t.0.join("installed/one/index.html"), b"tampered").unwrap();
    assert!(
        Generation::admit(
            "one",
            &generation,
            &routes(),
            Installation {
                host: &host,
                output: "installed/one",
                receipt: &receipt
            },
            4096,
            &NeverCancel
        )
        .is_err()
    );
    fs::remove_file(t.0.join("installed/one/index.html")).unwrap();
    assert!(
        Generation::admit(
            "one",
            &generation,
            &routes(),
            Installation {
                host: &host,
                output: "installed/one",
                receipt: &receipt
            },
            4096,
            &NeverCancel
        )
        .is_err()
    );
    struct Interrupt;
    impl InstallHooks for Interrupt {
        fn at(&self, point: InstallPoint) -> std::io::Result<()> {
            if point == InstallPoint::AfterNewRename {
                Err(std::io::Error::other("interrupted"))
            } else {
                Ok(())
            }
        }
    }
    let receipt = host
        .install_with(
            &generation,
            &destinations,
            "installed/two",
            &limits,
            &Interrupt,
        )
        .unwrap();
    assert!(
        Generation::admit(
            "two",
            &generation,
            &routes(),
            Installation {
                host: &host,
                output: "installed/two",
                receipt: &receipt
            },
            4096,
            &NeverCancel
        )
        .is_err()
    );
}
#[test]
fn immutable_held_generation_does_not_serve_mutated_installation() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    watch(&t, view.clone())
        .tick(
            &mut CopyBuilder {
                calls: 0,
                fail: false,
            },
            &mut MemoryPublisher,
            &Cancel::default(),
        )
        .unwrap();
    fs::write(t.0.join("installed/current/index.html"), b"unauthorized").unwrap();
    let entry = view.status().unwrap().last_installed.unwrap().entry;
    assert_eq!(&*view.respond("GET", &entry).unwrap().body, b"first");
    fs::remove_file(t.0.join("installed/current/index.html")).unwrap();
    assert_eq!(&*view.respond("GET", &entry).unwrap().body, b"first");
}
#[test]
fn collision_and_exposure_grammar_is_closed() {
    for path in [
        "",
        "../x",
        "a/../x",
        "a//b",
        "a/",
        "/a",
        "a%2fb",
        "a\\b",
        ".env",
        "a/.secret",
        "a.map",
        "café",
        "descriptor.json",
    ] {
        assert!(validate_route(path).is_err(), "{path}");
    }
    let t = Temp::new();
    t.setup();
    let host = t.host();
    let generation = accepted(b"one", "attempt");
    let receipt = host
        .install(
            &generation,
            &[("page".into(), "index.html".into())],
            "installed/one",
            &Limits::bounded(),
        )
        .unwrap();
    let mut duplicate = routes();
    duplicate.push(duplicate[0].clone());
    assert!(
        Generation::admit(
            "one",
            &generation,
            &duplicate,
            Installation {
                host: &host,
                output: "installed/one",
                receipt: &receipt
            },
            4096,
            &NeverCancel
        )
        .is_err()
    );
    assert!(
        Generation::admit(
            "one",
            &generation,
            &[],
            Installation {
                host: &host,
                output: "installed/one",
                receipt: &receipt
            },
            4096,
            &NeverCancel
        )
        .is_err()
    );
}
#[cfg(unix)]
#[test]
fn source_and_installed_symlinks_are_rejected() {
    use std::os::unix::fs::symlink;
    let t = Temp::new();
    t.setup();
    symlink(t.0.join("source.txt"), t.0.join("link")).unwrap();
    assert!(
        Sources {
            paths: vec!["link".into()],
            maximum_bytes: 4096
        }
        .observe(&t.host())
        .is_err()
    );
    let generation = accepted(b"complete", "attempt");
    let host = t.host();
    let receipt = host
        .install(
            &generation,
            &[("page".into(), "index.html".into())],
            "installed/one",
            &Limits::bounded(),
        )
        .unwrap();
    fs::remove_file(t.0.join("installed/one/index.html")).unwrap();
    symlink(t.0.join("source.txt"), t.0.join("installed/one/index.html")).unwrap();
    assert!(
        Generation::admit(
            "one",
            &generation,
            &routes(),
            Installation {
                host: &host,
                output: "installed/one",
                receipt: &receipt
            },
            4096,
            &NeverCancel
        )
        .is_err()
    );
}
#[test]
fn external_export_contains_only_inventory_and_sanitized_status() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    let root = t.0.join("export");
    let mut publisher = DirectoryPublisher::create(&root, 65536).unwrap();
    watch(&t, view.clone())
        .tick(
            &mut CopyBuilder {
                calls: 0,
                fail: false,
            },
            &mut publisher,
            &Cancel::default(),
        )
        .unwrap();
    assert_eq!(
        fs::read(root.join("g/epoch-1/index.html")).unwrap(),
        b"first"
    );
    assert!(!root.join("source.txt").exists());
    assert!(!root.join("__regen/client.js").exists());
    let bytes = fs::read(root.join("__regen/status.json")).unwrap();
    let status: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status["latest_attempt"], "installed");
    assert!(
        status["last_installed"]["descriptor_sha256"]
            .as_str()
            .unwrap()
            .len()
            == 64
    );
    assert!(DirectoryPublisher::create(&root, 65536).is_err());
}

fn publication_generation(t: &Temp, id: &str, bytes: &[u8], path: &str) -> Generation {
    let host = t.host();
    let accepted = accepted(bytes, id);
    let output = format!(
        "installed/publication-{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let receipt = host
        .install(
            &accepted,
            &[("page".into(), "index.html".into())],
            &output,
            &Limits::bounded(),
        )
        .unwrap();
    Generation::admit(
        id,
        &accepted,
        &[Route {
            artifact_id: "page".into(),
            path: path.into(),
            destination: "index.html".into(),
        }],
        Installation {
            host: &host,
            output: &output,
            receipt: &receipt,
        },
        4096,
        &NeverCancel,
    )
    .unwrap()
}

#[test]
fn descriptor_digest_is_independent_of_build_selection() -> FixtureResult {
    let t = Temp::new();
    t.setup();
    let generation = publication_generation(&t, "one", b"one", "index.html");
    // The profile registry bound by the inventory can change independently
    // of the descriptor's wire order and omission of an empty copies list.
    let inventory = regen_core::sha256(&accepted(b"one", "one").inventory_json()?);
    let digest = regen_core::sha256(b"one");
    let expected = format!(
        r#"{{"format":"regen.disposable-generation/1","build_id":"one","inventory_sha256":"{inventory}","resources":[{{"path":"index.html","media_type":"text/html","bytes":3,"sha256":"{digest}"}}]}}"#
    );
    assert_eq!(generation.descriptor(), expected.as_bytes());
    assert_eq!(
        generation.descriptor_sha256(),
        regen_core::sha256(expected.as_bytes())
    );
    Ok(())
}

fn publication_status(generation: &Generation) -> regen_dev::Status {
    let mut status = View::new("launch", "epoch", Mode::ReadOnly)
        .unwrap()
        .status()
        .unwrap();
    status.latest_attempt = Outcome::Installed;
    status.last_installed = Some(regen_dev::Installed {
        build_id: generation.build_id().into(),
        descriptor_sha256: generation.descriptor_sha256().into(),
        inventory_sha256: generation.inventory_sha256().into(),
        entry: format!(
            "/g/{}/{}",
            generation.build_id(),
            generation.resources()[0].path
        ),
        source_sha256: Vec::new(),
    });
    status
}

fn publication_bytes(generation: &Generation) -> u64 {
    generation.descriptor().len() as u64
        + generation
            .resources()
            .iter()
            .map(|resource| resource.bytes)
            .sum::<u64>()
}

#[test]
fn publication_missing_parent_refusal_allows_exact_restoration_and_retry() {
    let t = Temp::new();
    t.setup();
    let generation = publication_generation(&t, "one", b"one", "index.html");
    let export = t.0.join("export");
    let mut publisher = DirectoryPublisher::create(&export, 65536).unwrap();
    fs::remove_dir(export.join("__regen")).unwrap();
    assert!(
        publisher
            .commit(&publication_status(&generation), Some(&generation))
            .is_err()
    );
    assert!(!export.join("g/one").exists());
    fs::create_dir(export.join("__regen")).unwrap();
    publisher
        .commit(&publication_status(&generation), Some(&generation))
        .unwrap();
    assert_eq!(fs::read(export.join("g/one/index.html")).unwrap(), b"one");
}

#[test]
fn publication_quota_refusal_before_effects_allows_a_smaller_generation() {
    let t = Temp::new();
    t.setup();
    let small = publication_generation(&t, "small", b"small", "index.html");
    let large = publication_generation(&t, "large", &[b'x'; 4096], "index.html");
    let export = t.0.join("export");
    let mut publisher = DirectoryPublisher::create(&export, publication_bytes(&small)).unwrap();
    assert_eq!(
        publisher
            .commit(&publication_status(&large), Some(&large))
            .unwrap_err()
            .code,
        "limit_exceeded"
    );
    assert_eq!(fs::read_dir(export.join("g")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(export.join("__regen")).unwrap().count(), 0);
    publisher
        .commit(&publication_status(&small), Some(&small))
        .unwrap();
    assert_eq!(
        fs::read(export.join("g/small/index.html")).unwrap(),
        b"small"
    );
}

#[test]
fn exclusive_publication_collisions_before_effects_do_not_hold_the_publisher() {
    let t = Temp::new();
    t.setup();
    let export = t.0.join("export");
    let mut publisher = DirectoryPublisher::create(&export, 65536).unwrap();
    let idle = View::new("launch", "epoch", Mode::ReadOnly)
        .unwrap()
        .status()
        .unwrap();
    fs::write(export.join("__regen/status.pending"), b"foreign").unwrap();
    assert!(publisher.commit(&idle, None).is_err());
    assert!(!export.join("__regen/status.json").exists());
    assert_eq!(
        fs::read(export.join("__regen/status.pending")).unwrap(),
        b"foreign"
    );
    fs::remove_file(export.join("__regen/status.pending")).unwrap();
    publisher.commit(&idle, None).unwrap();

    let generation = publication_generation(&t, "one", b"one", "index.html");
    let before = fs::read(export.join("__regen/status.json")).unwrap();
    fs::create_dir(export.join("__regen/pending-one")).unwrap();
    assert!(
        publisher
            .commit(&publication_status(&generation), Some(&generation))
            .is_err()
    );
    assert_eq!(
        fs::read(export.join("__regen/status.json")).unwrap(),
        before
    );
    assert!(!export.join("g/one").exists());
    fs::remove_dir(export.join("__regen/pending-one")).unwrap();
    publisher
        .commit(&publication_status(&generation), Some(&generation))
        .unwrap();
    assert_eq!(fs::read(export.join("g/one/index.html")).unwrap(), b"one");
}

#[test]
fn retirement_integrity_refusal_can_resume_only_after_exact_tree_restoration() {
    for foreign in [false, true] {
        let t = Temp::new();
        t.setup();
        let first = publication_generation(&t, "one", b"one", "index.html");
        let second = publication_generation(&t, "two", b"two", "index.html");
        let export = t.0.join("export");
        let mut publisher = DirectoryPublisher::create(&export, 65536).unwrap();
        publisher
            .commit(&publication_status(&first), Some(&first))
            .unwrap();
        let status = publication_status(&second);
        publisher.commit(&status, Some(&second)).unwrap();
        let before = fs::read(export.join("__regen/status.json")).unwrap();
        let protected = export.join(if foreign {
            "g/one/foreign.txt"
        } else {
            "g/one/index.html"
        });
        fs::write(&protected, b"operator change").unwrap();
        assert_eq!(
            publisher.commit(&status, Some(&second)).unwrap_err().code,
            "view_export_changed"
        );
        assert_eq!(fs::read(&protected).unwrap(), b"operator change");
        assert_eq!(
            fs::read(export.join("__regen/status.json")).unwrap(),
            before
        );
        if foreign {
            fs::remove_file(&protected).unwrap();
        } else {
            fs::write(&protected, b"one").unwrap();
        }
        publisher.commit(&status, Some(&second)).unwrap();
        assert!(!export.join("g/one").exists());
        assert_eq!(fs::read(export.join("g/two/index.html")).unwrap(), b"two");
    }
}

#[test]
fn publication_effects_before_a_status_collision_permanently_hold_retry() {
    let t = Temp::new();
    t.setup();
    let export = t.0.join("export");
    let mut publisher = DirectoryPublisher::create(&export, 65536).unwrap();
    let idle = View::new("launch", "epoch", Mode::ReadOnly)
        .unwrap()
        .status()
        .unwrap();
    publisher.commit(&idle, None).unwrap();
    let before = fs::read(export.join("__regen/status.json")).unwrap();
    let generation = publication_generation(&t, "one", b"one", "index.html");
    fs::write(export.join("__regen/status.pending"), b"foreign").unwrap();
    assert!(
        publisher
            .commit(&publication_status(&generation), Some(&generation))
            .is_err()
    );
    assert_eq!(fs::read(export.join("g/one/index.html")).unwrap(), b"one");
    assert_eq!(
        fs::read(export.join("__regen/status.json")).unwrap(),
        before
    );
    fs::remove_file(export.join("__regen/status.pending")).unwrap();
    assert_eq!(
        publisher
            .commit(&publication_status(&generation), Some(&generation))
            .unwrap_err()
            .code,
        "view_export_uncertain"
    );
    assert_eq!(
        fs::read(export.join("__regen/status.json")).unwrap(),
        before
    );
}

#[test]
fn retirement_effects_before_a_quota_refusal_permanently_hold_retry() {
    let t = Temp::new();
    t.setup();
    let first = publication_generation(&t, "one", b"one", "index.html");
    let second = publication_generation(&t, "two", b"two", "index.html");
    let large = publication_generation(&t, "large", &[b'x'; 4096], "index.html");
    let export = t.0.join("export");
    let mut publisher = DirectoryPublisher::create(
        &export,
        publication_bytes(&first) + publication_bytes(&second),
    )
    .unwrap();
    publisher
        .commit(&publication_status(&first), Some(&first))
        .unwrap();
    let status = publication_status(&second);
    publisher.commit(&status, Some(&second)).unwrap();
    let before = fs::read(export.join("__regen/status.json")).unwrap();
    assert_eq!(
        publisher
            .commit(&publication_status(&large), Some(&large))
            .unwrap_err()
            .code,
        "limit_exceeded"
    );
    assert!(!export.join("g/one").exists());
    assert!(!export.join("g/large").exists());
    assert_eq!(fs::read(export.join("g/two/index.html")).unwrap(), b"two");
    assert_eq!(
        fs::read(export.join("__regen/status.json")).unwrap(),
        before
    );
    assert_eq!(
        publisher.commit(&status, Some(&second)).unwrap_err().code,
        "view_export_uncertain"
    );
}

#[test]
fn retained_build_identity_rejects_changed_bytes_or_descriptor_before_status_and_retirement() {
    let t = Temp::new();
    t.setup();
    let first = publication_generation(&t, "one", b"one", "index.html");
    let second = publication_generation(&t, "two", b"two", "index.html");
    let changed_bytes = publication_generation(&t, "one", b"different", "index.html");
    let changed_descriptor = publication_generation(&t, "one", b"one", "other.html");
    let export = t.0.join("export");
    let mut publisher = DirectoryPublisher::create(&export, 65536).unwrap();
    publisher
        .commit(&publication_status(&first), Some(&first))
        .unwrap();
    // The current ID must also match, not just a retired one.
    assert_eq!(
        publisher
            .commit(&publication_status(&changed_bytes), Some(&changed_bytes))
            .unwrap_err()
            .code,
        "view_generation_reused"
    );
    publisher
        .commit(&publication_status(&second), Some(&second))
        .unwrap();
    let before = fs::read(export.join("__regen/status.json")).unwrap();
    for changed in [&changed_bytes, &changed_descriptor] {
        assert_eq!(
            publisher
                .commit(&publication_status(changed), Some(changed))
                .unwrap_err()
                .code,
            "view_generation_reused"
        );
        assert_eq!(
            fs::read(export.join("__regen/status.json")).unwrap(),
            before
        );
        assert_eq!(
            fs::read(export.join("g/one/descriptor.json")).unwrap(),
            first.descriptor()
        );
        assert_eq!(fs::read(export.join("g/one/index.html")).unwrap(), b"one");
        assert!(!export.join("g/one/other.html").exists());
    }
    // Exact retained identity remains usable, including making an old generation current.
    let status = publication_status(&first);
    publisher.commit(&status, Some(&first)).unwrap();
    publisher.commit(&status, Some(&first)).unwrap();
    assert_eq!(
        fs::read(export.join("g/one/descriptor.json")).unwrap(),
        first.descriptor()
    );
    let published: serde_json::Value =
        serde_json::from_slice(&fs::read(export.join("__regen/status.json")).unwrap()).unwrap();
    assert_eq!(
        published["last_installed"]["descriptor_sha256"],
        first.descriptor_sha256()
    );
    assert_eq!(
        published["last_installed"]["inventory_sha256"],
        first.inventory_sha256()
    );
}

#[test]
fn fully_retired_ids_are_fully_written_not_treated_as_retained_reuse() {
    let t = Temp::new();
    t.setup();
    let first = publication_generation(&t, "one", b"one", "index.html");
    let replacement = publication_generation(&t, "one", b"replacement", "other.html");
    let export = t.0.join("export");
    let mut publisher = DirectoryPublisher::create(&export, 65536).unwrap();
    publisher
        .commit(&publication_status(&first), Some(&first))
        .unwrap();
    let idle = View::new("launch", "epoch", Mode::ReadOnly)
        .unwrap()
        .status()
        .unwrap();
    publisher.commit(&idle, None).unwrap();
    publisher.commit(&idle, None).unwrap();
    assert!(!export.join("g/one").exists());
    publisher
        .commit(&publication_status(&replacement), Some(&replacement))
        .unwrap();
    assert_eq!(
        fs::read(export.join("g/one/other.html")).unwrap(),
        b"replacement"
    );
    assert_eq!(
        fs::read(export.join("g/one/descriptor.json")).unwrap(),
        replacement.descriptor()
    );
    assert!(!export.join("g/one/index.html").exists());
}
#[test]
fn client_is_native_opt_in_only() {
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    assert_eq!(
        view.respond("GET", regen_dev::CLIENT_PATH).unwrap().status,
        404
    );
    #[cfg(not(feature = "refresh"))]
    assert!(View::new("launch", "epoch", Mode::Disposable).is_err());
    #[cfg(feature = "refresh")]
    {
        let view = View::new("launch", "epoch", Mode::Disposable).unwrap();
        let response = view.respond("GET", regen_dev::CLIENT_PATH).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(regen_core::sha256(&response.body), response.sha256);
    }
}

#[test]
fn duplicate_case_alias_and_multiple_writer_admission_have_no_build_effects() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    let mut duplicate = routes();
    duplicate.push(Route {
        artifact_id: "other".into(),
        path: "INDEX.html".into(),
        destination: "other.html".into(),
    });
    assert!(
        Watch::new(
            view.clone(),
            t.host(),
            Sources {
                paths: vec!["source.txt".into()],
                maximum_bytes: 4096
            },
            duplicate,
            "installed",
            Duration::from_millis(25),
            Limits::bounded()
        )
        .is_err()
    );
    let _owner = watch(&t, view.clone());
    assert!(
        Watch::new(
            view.clone(),
            t.host(),
            Sources {
                paths: vec!["source.txt".into()],
                maximum_bytes: 4096
            },
            routes(),
            "installed",
            Duration::from_millis(25),
            Limits::bounded()
        )
        .is_err()
    );
    assert_eq!(view.status().unwrap().attempt_sequence, 0);
}

#[test]
fn publisher_can_read_last_good_without_holding_the_status_mutex() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    struct ReadingPublisher(View);
    impl Publisher for ReadingPublisher {
        fn commit(&mut self, _: &regen_dev::Status, generation: Option<&Generation>) -> Result<()> {
            let _ = self.0.status()?;
            let _ = self.0.respond("GET", regen_dev::STATUS_PATH)?;
            if let Some(g) = generation {
                g.verify()?;
            }
            Ok(())
        }
    }
    watch(&t, view.clone())
        .tick(
            &mut CopyBuilder {
                calls: 0,
                fail: false,
            },
            &mut ReadingPublisher(view.clone()),
            &Cancel::default(),
        )
        .unwrap();
    assert_eq!(view.status().unwrap().latest_attempt, Outcome::Installed);
}

#[test]
fn canonical_generation_ids_cannot_escape_export_roots() {
    for id in ["a/b", "a/../b", "a:b", "/absolute", "../parent", "a%2fb"] {
        assert!(View::new(id, "epoch", Mode::ReadOnly).is_err());
        assert!(View::new("launch", id, Mode::ReadOnly).is_err());
    }
}

#[test]
fn sustained_edits_retire_owned_outputs_without_exhausting_a_launch() {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
    let mut watcher = watch(&t, view.clone());
    let mut builder = CopyBuilder {
        calls: 0,
        fail: false,
    };
    let export = t.0.join("export");
    let mut publisher = DirectoryPublisher::create(&export, 65536).unwrap();
    for n in 0..40 {
        let source = format!("source-{n}");
        fs::write(t.0.join("source.txt"), &source).unwrap();
        watcher
            .tick(&mut builder, &mut publisher, &Cancel::default())
            .unwrap();
        let status = view.status().unwrap();
        assert_eq!(status.latest_attempt, Outcome::Installed);
        let installed = status.last_installed.unwrap();
        assert_eq!(
            &*view.respond("GET", &installed.entry).unwrap().body,
            source.as_bytes()
        );
        assert_eq!(
            fs::read(export.join(installed.entry.trim_start_matches('/'))).unwrap(),
            source.as_bytes()
        );
        assert!(
            fs::read_dir(export.join("g")).unwrap().count() <= 2,
            "only current and retired exports may remain"
        );
        assert!(
            fs::read_dir(t.0.join("installed")).unwrap().count() <= 1,
            "install trees/journals must not accumulate"
        );
    }
    assert!(!export.join("g/epoch-1").exists());
    assert_eq!(
        fs::read(t.0.join("installed/current/index.html")).unwrap(),
        b"source-39"
    );
}

#[test]
fn retirement_preserves_changed_or_foreign_files_and_requires_native_reconciliation() {
    for foreign in [false, true] {
        let t = Temp::new();
        t.setup();
        let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
        let mut watcher = watch(&t, view.clone());
        let mut builder = CopyBuilder {
            calls: 0,
            fail: false,
        };
        let export = t.0.join("export");
        let mut publisher = DirectoryPublisher::create(&export, 65536).unwrap();
        watcher
            .tick(&mut builder, &mut publisher, &Cancel::default())
            .unwrap();
        fs::write(t.0.join("source.txt"), b"second").unwrap();
        watcher
            .tick(&mut builder, &mut publisher, &Cancel::default())
            .unwrap();
        let protected = export.join(if foreign {
            "g/epoch-1/foreign.txt"
        } else {
            "g/epoch-1/index.html"
        });
        fs::write(&protected, b"operator-owned change").unwrap();
        let current = view.status().unwrap().last_installed.unwrap();
        fs::write(t.0.join("source.txt"), b"third").unwrap();
        assert!(
            watcher
                .tick(&mut builder, &mut publisher, &Cancel::default())
                .is_err()
        );
        assert_eq!(fs::read(&protected).unwrap(), b"operator-owned change");
        assert_eq!(view.status().unwrap().latest_attempt, Outcome::Uncertain);
        assert_eq!(
            &*view.respond("GET", &current.entry).unwrap().body,
            b"second"
        );
        assert_eq!(
            fs::read(export.join(current.entry.trim_start_matches('/'))).unwrap(),
            b"second"
        );
        assert_eq!(builder.calls, 2);
        fs::write(t.0.join("source.txt"), b"fourth").unwrap();
        assert!(
            watcher
                .tick(&mut builder, &mut publisher, &Cancel::default())
                .is_err()
        );
        assert_eq!(
            builder.calls, 2,
            "an unresolved publisher must not silently resume"
        );
    }
}

#[test]
fn portable_device_and_file_directory_aliases_reject_before_build() {
    let t = Temp::new();
    t.setup();
    for path in [
        "NUL.txt",
        "CON",
        "COM1.png",
        "name.",
        "asset.MAP",
        "Descriptor.json/asset",
    ] {
        let view = View::new("launch", "epoch", Mode::ReadOnly).unwrap();
        let selected = vec![Route {
            artifact_id: "page".into(),
            path: path.into(),
            destination: "index.html".into(),
        }];
        assert!(
            Watch::new(
                view.clone(),
                t.host(),
                Sources {
                    paths: vec!["source.txt".into()],
                    maximum_bytes: 4096
                },
                selected,
                "installed",
                Duration::from_millis(25),
                Limits::bounded()
            )
            .is_err(),
            "{path}"
        );
        assert_eq!(view.status().unwrap().attempt_sequence, 0);
    }
    let selected = vec![
        Route {
            artifact_id: "one".into(),
            path: "a".into(),
            destination: "one.html".into(),
        },
        Route {
            artifact_id: "two".into(),
            path: "a/b".into(),
            destination: "two.html".into(),
        },
    ];
    assert!(
        Watch::new(
            View::new("launch", "epoch", Mode::ReadOnly).unwrap(),
            t.host(),
            Sources {
                paths: vec!["source.txt".into()],
                maximum_bytes: 4096
            },
            selected,
            "installed",
            Duration::from_millis(25),
            Limits::bounded()
        )
        .is_err()
    );
}

/// Counts what a watch asks of its builder between builds.
struct Counted {
    selections: usize,
    builds: usize,
    refuse_selection: bool,
}
impl Builder for Counted {
    fn sources(&mut self, _: &HostRoot, current: &Sources) -> Result<Sources> {
        self.selections += 1;
        if self.refuse_selection {
            return Err(Error::invalid("fixture", "configuration unreadable"));
        }
        Ok(current.clone())
    }
    fn build(
        &mut self,
        sources: &[CapturedSource],
        id: &str,
        _: &dyn Cancellation,
    ) -> std::result::Result<regen_dev::watch::Built, regen_build::EvaluationFailure> {
        self.builds += 1;
        build_source(sources, id)
    }
}

#[test]
fn an_idle_watch_reads_metadata_and_no_bytes_until_a_source_changes() -> FixtureResult {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly)?;
    let mut watcher = watch(&t, view.clone());
    let mut builder = Counted {
        selections: 0,
        builds: 0,
        refuse_selection: false,
    };
    let mut tick =
        |builder: &mut Counted| watcher.tick(builder, &mut MemoryPublisher, &Cancel::default());
    assert!(tick(&mut builder)?.changed);
    // The first observation may fall inside the timestamp window of the write
    // that created the file; one more read settles it.
    std::thread::sleep(Duration::from_millis(60));
    assert!(!tick(&mut builder)?.changed);
    let selections = builder.selections;
    for _ in 0..5 {
        assert!(!tick(&mut builder)?.changed);
    }
    assert_eq!(
        builder.selections, selections,
        "an idle tick neither selects nor captures sources"
    );
    assert_eq!(builder.builds, 1);
    // A same-length edit right after a capture is still seen: a racy
    // observation is checked by its bytes.
    fs::write(t.0.join("source.txt"), b"fresh")?;
    assert!(tick(&mut builder)?.changed);
    fs::write(t.0.join("source.txt"), b"third")?;
    assert!(tick(&mut builder)?.changed);
    let installed = view.status()?.last_installed.ok_or("no installed page")?;
    assert_eq!(&*view.respond("GET", &installed.entry)?.body, b"third");
    assert_eq!(builder.builds, 3);
    Ok(())
}

#[test]
fn an_unavailable_selection_is_retried_without_a_metadata_change() -> FixtureResult {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly)?;
    let mut watcher = watch(&t, view.clone());
    let mut builder = Counted {
        selections: 0,
        builds: 0,
        refuse_selection: false,
    };
    let mut tick =
        |builder: &mut Counted| watcher.tick(builder, &mut MemoryPublisher, &Cancel::default());
    tick(&mut builder)?;
    fs::write(t.0.join("source.txt"), b"broken")?;
    std::thread::sleep(Duration::from_millis(60));
    builder.refuse_selection = true;
    assert!(tick(&mut builder).is_err());
    let failed = view.status()?;
    assert_eq!(failed.latest_attempt, Outcome::Failed);
    let selections = builder.selections;
    for _ in 0..5 {
        assert!(!tick(&mut builder)?.changed);
    }
    assert_eq!(builder.selections, selections, "quiet ticks do not retry");
    assert_eq!(
        view.status()?.event_sequence,
        failed.event_sequence,
        "one failure, one report"
    );
    builder.refuse_selection = false;
    std::thread::sleep(regen_dev::watch::FULL_CHECK);
    assert!(tick(&mut builder)?.changed);
    let installed = view.status()?.last_installed.ok_or("no installed page")?;
    assert_eq!(&*view.respond("GET", &installed.entry)?.body, b"broken");
    Ok(())
}

#[test]
fn a_deleted_selected_source_names_the_path_and_native_cause() -> FixtureResult {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly)?;
    let mut watcher = watch(&t, view);
    let mut builder = CopyBuilder {
        calls: 0,
        fail: false,
    };
    watcher.tick(&mut builder, &mut MemoryPublisher, &Cancel::default())?;
    fs::remove_file(t.0.join("source.txt"))?;
    let failure = watcher
        .tick(&mut builder, &mut MemoryPublisher, &Cancel::default())
        .err()
        .ok_or("watch accepted a deleted source")?;
    assert!(
        failure.error.message.contains("source.txt"),
        "{}",
        failure.error
    );
    let cause = t
        .host()
        .capture("source.txt", 1)
        .err()
        .ok_or("captured a deleted source")?;
    assert_eq!(failure.error.code, cause.code);
    Ok(())
}

/// Installs a page and, beside it, a copied file it binds by length and digest,
/// as a site build's copy path does.
struct WithCopy<'a> {
    copy: &'a [u8],
    route: &'static str,
}
impl Builder for WithCopy<'_> {
    fn build(
        &mut self,
        sources: &[CapturedSource],
        id: &str,
        _: &dyn Cancellation,
    ) -> std::result::Result<regen_dev::watch::Built, regen_build::EvaluationFailure> {
        build_source(sources, id)
    }
    fn install(
        &mut self,
        host: &HostRoot,
        generation: &AcceptedGeneration,
        destinations: &[(String, String)],
        output: &str,
        limits: &Limits,
    ) -> Result<regen_build::host::InstallObservation> {
        let observation = host.install(generation, destinations, output, limits)?;
        // The copy path cleans up under its own lock, then the copy is in place.
        host.recover(output, regen_build::host::RecoveryAction::Cleanup, limits)?;
        let path = host.comparison_path(&format!("{output}/media/clip.bin"))?;
        let parent = path
            .parent()
            .ok_or_else(|| Error::invalid("fixture", "missing copy parent"))?;
        fs::create_dir_all(parent)
            .and_then(|()| fs::write(&path, self.copy))
            .map_err(|error| Error::invalid("fixture", error.to_string()))?;
        Ok(observation)
    }
    fn installed_clean(&self) -> bool {
        true
    }
    fn copies(&self) -> Vec<regen_dev::Copied> {
        vec![regen_dev::Copied {
            path: self.route.into(),
            destination: "media/clip.bin".into(),
            media_type: "application/octet-stream".into(),
            bytes: self.copy.len() as u64,
            sha256: regen_core::sha256(self.copy),
        }]
    }
}

#[test]
fn copied_routes_share_the_generated_export_tree_before_installation() -> FixtureResult {
    struct Copies(&'static [&'static str]);
    impl Builder for Copies {
        fn build(
            &mut self,
            sources: &[CapturedSource],
            id: &str,
            _: &dyn Cancellation,
        ) -> Result<regen_dev::watch::Built, regen_build::EvaluationFailure> {
            build_source(sources, id)
        }
        fn copies(&self) -> Vec<regen_dev::Copied> {
            self.0
                .iter()
                .enumerate()
                .map(|(index, path)| regen_dev::Copied {
                    path: (*path).into(),
                    destination: format!("media/{index}.bin"),
                    media_type: "application/octet-stream".into(),
                    bytes: 4,
                    sha256: regen_core::sha256(b"clip"),
                })
                .collect()
        }
    }

    const CASES: &[(&[&str], &str)] = &[
        (&["INDEX.html"], "target_collision"),
        (&["Index.html/child"], "target_collision"),
        (&["media/clip", "MEDIA/Clip"], "target_collision"),
        (&["media/clip", "Media"], "target_collision"),
        (&["aux.bin"], "target_collision"),
        (&["index.html"], "view_inventory"),
        (&["media/clip", "media/clip"], "view_inventory"),
    ];
    for &(paths, code) in CASES {
        let t = Temp::new();
        t.setup();
        let view = View::new("launch", "epoch", Mode::ReadOnly)?;
        let failure = watch(&t, view.clone())
            .tick(&mut Copies(paths), &mut MemoryPublisher, &Cancel::default())
            .err()
            .ok_or("installed colliding served paths")?;
        assert_eq!(failure.error.code, code, "{paths:?}");
        let status = view.status()?;
        assert_eq!(status.latest_attempt, Outcome::Failed);
        assert_eq!(status.diagnostic, "invalid_routes");
        assert!(!t.0.join("installed/current").exists());
    }
    Ok(())
}

#[test]
fn an_admitted_copy_survives_slot_replacement_and_a_rejected_route() -> FixtureResult {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly)?;
    let mut watcher = watch(&t, view.clone());
    // Larger than the view's 8 MiB of held generation bytes.
    let copy: Vec<u8> = (0..9 * 1024 * 1024u32).map(|n| (n % 253) as u8).collect();
    let mut builder = WithCopy {
        copy: &copy,
        route: "media/clip.bin",
    };
    watcher.tick(&mut builder, &mut MemoryPublisher, &Cancel::default())?;
    let installed = view.status()?.last_installed.ok_or("no installed page")?;
    let prefix = installed.entry.trim_end_matches("index.html");
    let clip = format!("{prefix}media/clip.bin");
    let response = view.respond("GET", &clip)?;
    assert_eq!(response.status, 200);
    assert_eq!(response.length, copy.len() as u64);
    assert!(response.body.is_empty(), "the view holds no copied bytes");
    let file = response.file.ok_or("expected a disk-backed response")?;
    let mut read = vec![0; copy.len()];
    file.read_exact_at(0, &mut read)?;
    assert_eq!(read, copy);
    let descriptor: serde_json::Value = serde_json::from_slice(
        &view
            .respond("GET", &format!("{prefix}descriptor.json"))?
            .body,
    )?;
    let digest = descriptor
        .get("copies")
        .and_then(|copies| copies.get(0))
        .and_then(|first| first.get("sha256"))
        .ok_or("missing copied file digest")?;
    assert_eq!(digest, &regen_core::sha256(&copy));
    builder.route = "private.map";
    fs::write(t.0.join("source.txt"), b"new page")?;
    let refusal = watcher
        .tick(&mut builder, &mut MemoryPublisher, &Cancel::default())
        .err()
        .ok_or("accepted a source map route")?;
    assert_eq!(refusal.error.code, "view_route");
    assert_eq!(
        fs::read(t.0.join("installed/current/index.html"))?,
        b"first"
    );
    let media = t.0.join("installed/current/media");
    fs::rename(&media, t.0.join("old-media"))?;
    fs::create_dir(&media)?;
    read.fill(7);
    fs::write(media.join("clip.bin"), &read)?;
    // Both a response already handed out and a new request use the old bytes.
    for held in [
        file,
        view.respond("GET", &clip)?
            .file
            .ok_or("missing retained copy")?,
    ] {
        held.read_exact_at(0, &mut read)?;
        assert_eq!(read, copy);
        assert!(held.read_exact_at(copy.len() as u64, &mut [0]).is_err());
    }
    Ok(())
}

const PAGE_TAIL: &[u8] = b"<p>Last paragraph</p>";

fn refuse_copy_admission(
    prepare: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
) -> FixtureResult<Error> {
    let t = Temp::new();
    t.setup();
    let host = t.host();
    let generation = accepted(b"page", "one");
    let output = "installed/one";
    let receipt = host.install(
        &generation,
        &[("page".into(), "index.html".into())],
        output,
        &Limits::bounded(),
    )?;
    let copied = regen_dev::Copied {
        path: "media/clip.bin".into(),
        destination: "media/clip.bin".into(),
        media_type: "application/octet-stream".into(),
        bytes: 4,
        sha256: regen_core::sha256(b"clip"),
    };
    prepare(&t.0.join(output))?;
    Generation::admit_with_copies(
        "one",
        &generation,
        &routes(),
        &[copied],
        Installation {
            host: &host,
            output,
            receipt: &receipt,
        },
        4096,
        &NeverCancel,
    )
    .err()
    .ok_or_else(|| "invalid copied file was admitted".into())
}

#[cfg(unix)]
#[test]
fn copy_admission_refuses_links_in_the_file_and_parent() -> FixtureResult {
    use std::os::unix::fs::symlink;

    refuse_copy_admission(|root| {
        fs::create_dir(root.join("media"))?;
        fs::write(root.join("media/original.bin"), b"clip")?;
        symlink("original.bin", root.join("media/clip.bin"))
    })?;
    refuse_copy_admission(|root| {
        fs::create_dir(root.join("original"))?;
        fs::write(root.join("original/clip.bin"), b"clip")?;
        symlink("original", root.join("media"))
    })?;
    Ok(())
}

#[test]
fn copy_admission_refuses_same_length_digest_mismatch() -> FixtureResult {
    let refusal = refuse_copy_admission(|root| {
        fs::create_dir(root.join("media"))?;
        let copy = root.join("media/clip.bin");
        fs::write(&copy, b"clip")?;
        fs::write(copy, b"edit")
    })?;
    assert_eq!(refusal.code, "view_copy");
    Ok(())
}

struct LargePage<'a> {
    page: &'a [u8],
    copied: WithCopy<'a>,
}

impl Builder for LargePage<'_> {
    fn build(
        &mut self,
        _: &[CapturedSource],
        id: &str,
        _: &dyn Cancellation,
    ) -> std::result::Result<regen_dev::watch::Built, regen_build::EvaluationFailure> {
        let declarations = [DeclarationStorage::new(
            "page",
            "primary",
            "text/html",
            BindingStorage::new(
                "asset-inventory-and-opaque-copy",
                "1.0.0",
                regen_build::PROFILES_SHA256,
            )?,
            self.page.len() as u64,
        )?];
        let limits = Limits::bounded();
        let mut sink = StagingSink::new(&declarations, &limits)?;
        declarations
            .iter()
            .try_for_each(|declaration| {
                declaration.with_view(|d| {
                    let stream = sink.begin(d)?;
                    sink.write(stream, self.page)?;
                    sink.end(stream)
                })
            })
            .map_err(|error| Error::invalid("fixture", format!("stage test page: {error:?}")))?;
        Ok(regen_dev::watch::Built {
            generation: sink.finish(id)?,
            provider_diagnostics: regen_build::ProviderDiagnostics::default(),
        })
    }

    fn disk_pages(&self) -> bool {
        true
    }

    fn install(
        &mut self,
        host: &HostRoot,
        generation: &AcceptedGeneration,
        destinations: &[(String, String)],
        output: &str,
        limits: &Limits,
    ) -> Result<regen_build::host::InstallObservation> {
        self.copied
            .install(host, generation, destinations, output, limits)
    }

    fn installed_clean(&self) -> bool {
        true
    }

    fn copies(&self) -> Vec<regen_dev::Copied> {
        self.copied.copies()
    }
}

#[test]
fn directory_publisher_exports_spilled_pages_and_copies() -> FixtureResult {
    let t = Temp::new();
    t.setup();
    let view = View::new("launch", "epoch", Mode::ReadOnly)?;
    let root = t.0.join("export");
    let in_memory_limit = usize::try_from(regen_dev::MAX_GENERATION_BYTES)?;
    let mut page = Vec::with_capacity(in_memory_limit + PAGE_TAIL.len());
    page.extend_from_slice(b"<title>Large page</title>");
    page.resize(in_memory_limit, b'x');
    page.extend_from_slice(PAGE_TAIL);
    let copy = b"exported copy";
    let mut builder = LargePage {
        page: &page,
        copied: WithCopy {
            copy,
            route: "media/clip.bin",
        },
    };
    let mut publisher = DirectoryPublisher::create(&root, regen_dev::MAX_GENERATION_BYTES * 2)?;
    watch(&t, view.clone()).tick(&mut builder, &mut publisher, &Cancel::default())?;
    let entry = view
        .status()?
        .last_installed
        .ok_or("no installed page")?
        .entry;
    let response = view.respond("GET", &entry)?;
    assert_eq!(response.status, 200);
    assert_eq!(response.length, page.len() as u64);
    assert!(response.body.is_empty());
    let mut end = [0; PAGE_TAIL.len()];
    response
        .file
        .ok_or("expected a disk-backed response")?
        .read_exact_at(regen_dev::MAX_GENERATION_BYTES, &mut end)?;
    assert_eq!(end.as_slice(), PAGE_TAIL);
    let export = root.join(entry.trim_start_matches('/'));
    assert_eq!(fs::read(&export)?, page);
    assert_eq!(
        fs::read(export.with_file_name("media").join("clip.bin"))?,
        copy
    );
    Ok(())
}
