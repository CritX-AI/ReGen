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
        Ok(regen_dev::watch::Built {
            generation: accepted(&sources[0].bytes, id),
            provider_diagnostics: Default::default(),
        })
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
            fs::write(&self.0, b"new source").unwrap();
            Ok(regen_dev::watch::Built {
                generation: accepted(&sources[0].bytes, id),
                provider_diagnostics: Default::default(),
            })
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
                provider_diagnostics: Default::default(),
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
                provider_diagnostics: Default::default(),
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
fn descriptor_digest_is_independent_of_build_selection() {
    let t = Temp::new();
    t.setup();
    let generation = publication_generation(&t, "one", b"one", "index.html");
    assert_eq!(
        generation.descriptor_sha256(),
        "a230ff18121ca339a224cd3b58e7236d432cb9f4f8c34fe4f9b633910082fe9f"
    );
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
