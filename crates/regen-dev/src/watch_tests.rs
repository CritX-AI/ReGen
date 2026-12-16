// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_build::{DeclarationStorage, StagingSink};
use regen_core::{BindingStorage, OutputSink};
use std::{fs, path::PathBuf, sync::atomic::AtomicU64};

#[test]
fn overflow_is_explicit_without_publication_or_counter_reset() {
    let view = View::new("launch", "epoch", crate::Mode::ReadOnly).unwrap();
    let host = Arc::new(HostRoot::authorize(&std::env::temp_dir()).unwrap());
    let watch = Watch {
        view: view.clone(),
        host,
        sources: Sources {
            paths: vec![],
            maximum_bytes: 1,
        },
        routes: vec![],
        output_prefix: "unused".into(),
        limits: Limits::bounded(),
        interval: Duration::from_millis(25),
        observed: None,
        pending: true,
        signatures: None,
        verified: None,
        unavailable: false,
        copied: Vec::new(),
        copied_signatures: None,
        copied_checks: Vec::new(),
        copies_checked: None,
        copies_need_verification: false,
        copy_probe: None,
    };
    struct Deny;
    impl Publisher for Deny {
        fn commit(&mut self, _: &Status, _: Option<&Generation>) -> Result<()> {
            panic!("overflow must not publish")
        }
    }
    view.state.lock().unwrap().status.event_sequence = u64::MAX;
    assert!(
        watch
            .transition(Outcome::Started, "building", true, &mut Deny)
            .is_err()
    );
    assert_eq!(view.status().unwrap().event_sequence, u64::MAX);
    {
        let mut state = view.state.lock().unwrap();
        state.status.event_sequence = 0;
        state.status.attempt_sequence = u64::MAX;
    }
    assert!(
        watch
            .transition(Outcome::Started, "building", true, &mut Deny)
            .is_err()
    );
    assert_eq!(view.status().unwrap().attempt_sequence, u64::MAX);
    assert_eq!(view.status().unwrap().event_sequence, 0);
}

struct TestDir(PathBuf);
impl TestDir {
    fn new() -> std::io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "regen-dev-watch-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const COPY: &str = "copy.bin";
type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
type BuildTick = std::result::Result<Tick, regen_build::EvaluationFailure>;

struct CopyBuilder {
    host: Arc<HostRoot>,
    cached: Option<Vec<u8>>,
    verifications: usize,
    source_count: usize,
    copy_count: usize,
}
impl Builder for CopyBuilder {
    fn sources(&mut self, _: &HostRoot, current: &Sources) -> Result<Sources> {
        let mut sources = current.clone();
        sources.paths.resize_with(self.source_count, String::new);
        Ok(sources)
    }

    fn copied_sources(&self) -> Vec<String> {
        let mut paths = vec![COPY.into()];
        paths.resize_with(self.copy_count, String::new);
        paths
    }

    fn verify_copies(&mut self) {
        self.cached = None;
        self.verifications += 1;
    }

    fn build(
        &mut self,
        _: &[CapturedSource],
        attempt: &str,
        _: &dyn Cancellation,
    ) -> std::result::Result<Built, regen_build::EvaluationFailure> {
        let bytes = match self.cached.take() {
            Some(bytes) => bytes,
            None => self.host.capture(COPY, 16)?,
        };
        let declarations = [DeclarationStorage::new(
            "page",
            "primary",
            "text/html",
            BindingStorage::new(
                "asset-inventory-and-opaque-copy",
                "1.0.0",
                regen_build::PROFILES_SHA256,
            )?,
            16,
        )?];
        let mut sink = StagingSink::new(&declarations, &Limits::bounded())?;
        declarations[0]
            .with_view(|declaration| {
                let stream = sink.begin(declaration)?;
                sink.write(stream, &bytes)?;
                sink.end(stream)
            })
            .map_err(|error| Error::invalid("copy_fixture", format!("{error:?}")))?;
        self.cached = Some(bytes);
        Ok(Built {
            generation: sink.finish(attempt)?,
            provider_diagnostics: regen_build::ProviderDiagnostics::default(),
        })
    }
}

struct CopyFixture {
    directory: TestDir,
    watch: Watch,
    builder: CopyBuilder,
    row: Signature,
}
impl CopyFixture {
    fn new() -> TestResult<Self> {
        let directory = TestDir::new()?;
        fs::write(directory.0.join("source.txt"), b"page")?;
        fs::write(directory.0.join(COPY), b"old")?;
        fs::create_dir(directory.0.join("output"))?;
        let host = Arc::new(HostRoot::authorize(&directory.0)?);
        let row = signature(&host, COPY).ok_or("missing copied-file metadata")?;
        let watch = Watch::new(
            View::new("launch", "epoch", crate::Mode::ReadOnly)?,
            host.clone(),
            Sources {
                paths: vec!["source.txt".into()],
                maximum_bytes: 16,
            },
            vec![Route {
                artifact_id: "page".into(),
                path: "index.html".into(),
                destination: "index.html".into(),
            }],
            "output",
            Duration::from_millis(25),
            Limits::bounded(),
        )?;
        Ok(Self {
            directory,
            watch,
            builder: CopyBuilder {
                host,
                cached: None,
                verifications: 0,
                source_count: 1,
                copy_count: 1,
            },
            row,
        })
    }

    fn overwrite(&self) -> std::io::Result<()> {
        fs::write(self.directory.0.join(COPY), b"new")
    }

    fn tick(&mut self, settled: bool, trusted: bool) -> BuildTick {
        self.watch.copy_probe = Some((
            Signatures {
                // Replay one filesystem timestamp tick across the overwrite.
                rows: vec![Some(self.row.clone())],
                settled,
            },
            trusted,
        ));
        self.watch
            .tick(&mut self.builder, &mut MemoryPublisher, &Cancel::default())
    }

    fn assert_page(&self, bytes: &[u8]) -> TestResult {
        let view = &self.watch.view;
        let installed = view
            .status()?
            .last_installed
            .ok_or("missing installation")?;
        assert_eq!(&*view.respond("GET", &installed.entry)?.body, bytes);
        Ok(())
    }
}

#[test]
fn oversized_metadata_never_establishes_an_unchanged_selection() -> TestResult {
    let directory = TestDir::new()?;
    let host = HostRoot::authorize(&directory.0)?;
    let mut sources = Sources {
        paths: Vec::new(),
        maximum_bytes: 16,
    };
    let empty = sources.signatures(&host);
    assert!(empty.unchanged_since(&empty));
    sources.paths.resize_with(MAX_SOURCES + 1, String::new);
    let refused = sources.signatures(&host);
    assert_eq!(refused.rows, empty.rows);
    assert!(!refused.unchanged_since(&refused));
    assert!(!refused.unchanged_since(&empty));
    assert!(!empty.unchanged_since(&refused));
    assert_eq!(
        sources
            .capture(&host)
            .err()
            .ok_or("accepted oversized capture")?
            .code,
        "limit_exceeded"
    );
    Ok(())
}

#[test]
fn oversized_selections_leave_the_last_good_watch_set_pollable() -> TestResult {
    for (sources, copies) in [(MAX_SOURCES + 1, 1), (1, crate::MAX_COPIES + 1)] {
        let mut fixture = CopyFixture::new()?;
        fixture.tick(true, true)?;
        fixture.builder.source_count = sources;
        fixture.builder.copy_count = copies;
        let source = fixture.directory.0.join("source.txt");
        fs::write(&source, b"changed")?;
        let failure = fixture
            .tick(true, true)
            .err()
            .ok_or("accepted oversized selection")?;
        assert_eq!(failure.error.code, "limit_exceeded");
        let status = fixture.watch.view.status()?;
        assert_eq!(status.latest_attempt, Outcome::Failed);
        assert_eq!(status.diagnostic, "source_unavailable");
        assert_eq!(status.attempt_sequence, 1);
        assert_eq!(fixture.watch.sources.paths, ["source.txt"]);
        assert_eq!(fixture.watch.copied, [COPY]);
        fixture.assert_page(b"old")?;
        assert!(!fixture.tick(true, true)?.changed);
        fixture.builder.source_count = 1;
        fixture.builder.copy_count = 1;
        fs::write(source, b"fixed")?;
        assert!(fixture.tick(true, true)?.changed);
        assert_eq!(
            fixture.watch.view.status()?.latest_attempt,
            Outcome::Installed
        );
    }
    Ok(())
}

#[test]
fn a_racy_copy_is_rebuilt_after_a_same_signature_overwrite() -> TestResult {
    let mut fixture = CopyFixture::new()?;
    assert!(fixture.tick(false, true)?.changed);
    fixture.assert_page(b"old")?;
    fixture.overwrite()?;
    assert!(fixture.tick(true, true)?.changed);
    fixture.assert_page(b"new")?;

    let verifications = fixture.builder.verifications;
    fs::write(fixture.directory.0.join("source.txt"), b"edit")?;
    assert!(fixture.tick(true, true)?.changed);
    assert_eq!(
        fixture.builder.verifications, verifications,
        "a parsed-only edit must not reverify settled trusted copies"
    );
    Ok(())
}

#[test]
fn a_copy_without_settled_trusted_metadata_is_rebuilt_by_its_periodic_hash() -> TestResult {
    for (settled, trusted) in [(true, false), (false, true)] {
        let mut fixture = CopyFixture::new()?;
        assert!(fixture.tick(settled, trusted)?.changed);
        fixture.assert_page(b"old")?;
        fixture.overwrite()?;
        let due = Instant::now().checked_sub(FULL_CHECK);
        fixture.watch.verified = due;
        fixture.watch.copies_checked = due;
        assert!(fixture.tick(settled, trusted)?.changed);
        fixture.assert_page(b"new")?;
    }
    Ok(())
}
