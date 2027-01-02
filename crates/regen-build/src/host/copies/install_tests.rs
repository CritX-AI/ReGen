// SPDX-License-Identifier: Apache-2.0
use super::meter::{HASH_TIME, READ_TIME, WRITE_TIME};
use crate::{
    AcceptedGeneration, StagingSink,
    host::{HostRoot, InstallHooks, InstallOutcome, InstallPoint, NoFault, RecoveryAction},
};
use regen_core::{
    Cancellation, CopyBinding, Error, NeverCancel, OutputSink, SinkError,
    contracts::{
        Diagnostic, DiagnosticPhase, DiagnosticSeverity, Disposition, Id, Limits,
        OutputDeclaration, OutputDeclarationKind, Text,
    },
};
use std::{
    cell::Cell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

type Test = Result<(), Box<dyn std::error::Error>>;
struct Root(PathBuf);
/// The filesystems the identity tests run on: the system temporary directory
/// and each directory named in `REGEN_IDENTITY_TEST_ROOTS` (a path list, one
/// directory per filesystem type to exercise).
fn filesystems() -> Vec<PathBuf> {
    let mut roots = vec![std::env::temp_dir()];
    if let Some(list) = std::env::var_os("REGEN_IDENTITY_TEST_ROOTS") {
        roots.extend(std::env::split_paths(&list).filter(|p| !p.as_os_str().is_empty()));
    }
    roots
}
impl Root {
    fn new() -> std::io::Result<Self> {
        Self::new_in(&std::env::temp_dir())
    }
    fn new_in(base: &Path) -> std::io::Result<Self> {
        static N: AtomicU64 = AtomicU64::new(0);
        let path = base.join(format!(
            "regen-copy-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        // Observe the same physical root as HostRoot, including macOS /var
        // aliases and Windows short names and verbatim paths.
        Ok(Self(path.canonicalize()?))
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn generated(limits: &Limits) -> regen_core::Result<AcceptedGeneration> {
    StagingSink::new(&[], limits)?.finish("copy-test")
}

#[test]
fn v2_copy_admission_is_independent_of_generated_and_control_files() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits {
        artifacts: 1030,
        resources: 1030,
        outputs: 1,
        ..Limits::bounded()
    };
    let declarations = [derived_declaration("page", 32)?];
    let mut sink = StagingSink::new(&declarations, &limits)?;
    let [page] = &declarations;
    let stream = page.with_view(|d| sink.begin(d)).map_err(sink_io)?;
    sink.write(stream, b"page").map_err(sink_io)?;
    sink.end(stream).map_err(sink_io)?;
    let generation = sink.finish("combined-count")?;
    let destinations = [("page".to_owned(), "index.html".to_owned())];
    fs::write(root.0.join("asset"), b"copy")?;

    let build =
        |previous: &[CopyBinding]| -> Result<_, Box<dyn std::error::Error>> {
            let mut stage = host.stage_copies("out", &limits)?;
            stage.stage_control_bytes("sitemap.xml", b"sitemap", &NeverCancel)?;
            for i in 0..3 {
                stage.stage_file("asset", "asset", &format!("assets/{i}"), &NeverCancel)?;
            }
            Ok(stage.install_and_clean(
                &generation,
                &destinations,
                previous,
                &NeverCancel,
                &NoFault,
            )?)
        };
    let (first, report) = build(&[])?;
    assert_eq!(first.outcome, InstallOutcome::New);
    assert_eq!(report.installed.len(), 3);
    assert_eq!(fs::read(root.0.join("out/index.html"))?, b"page");
    assert_eq!(fs::read(root.0.join("out/sitemap.xml"))?, b"sitemap");
    assert_eq!(fs::read(root.0.join("out/assets/2"))?, b"copy");
    let previous: Vec<_> = report
        .installed
        .iter()
        .map(|receipt| receipt.binding().clone())
        .collect();
    let (_, second) = build(&previous)?;
    assert_eq!(
        second.kept, 3,
        "the previous combined tree should fit and stay unchanged"
    );

    let mut over = host.stage_copies("overflow", &limits)?;
    for i in 0..3 {
        over.stage_file("asset", "asset", &format!("assets/{i}"), &NeverCancel)?;
    }
    let error = over
        .stage_file("asset", "asset", "assets/extra", &NeverCancel)
        .err()
        .ok_or_else(|| {
            Error::missing("the fourth copy must not consume a generated or control slot")
        })?;
    assert!(
        error
            .message
            .contains("copied files: observed 4, allowed 3"),
        "{error}"
    );
    assert!(error.message.contains("--capacity "), "{error}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn native_capture_and_open_agree_without_relaxing_portable_destinations() -> Test {
    use std::io::Read as _;
    let root = Root::new()?;
    fs::write(root.0.join("con.reqif"), b"native input")?;
    let host = HostRoot::authorize(&root.0)?;
    let mut opened = Vec::new();
    host.open_regular_no_follow(Path::new("con.reqif"))?
        .read_to_end(&mut opened)?;
    assert_eq!(host.capture("con.reqif", 64)?, opened);
    assert_eq!(opened, b"native input");
    assert!(super::destination_key("con.reqif").is_err());
    Ok(())
}

fn derived_declaration(id: &str, maximum: u64) -> regen_core::Result<crate::DeclarationStorage> {
    let profile = regen_core::BindingStorage::new("bytes", "1.0.0", regen_core::sha256(b"bytes"))?;
    crate::DeclarationStorage::new(id, "primary", "application/octet-stream", profile, maximum)
}

fn sink_io(error: SinkError) -> std::io::Error {
    std::io::Error::other(format!("{error:?}"))
}

const DERIVED_PATHS: [(&str, (&str, &str)); 2] = [
    ("a", ("source-a", "assets/a")),
    ("b", ("source-b", "assets/b")),
];

#[test]
fn replacing_a_reused_slot_changes_only_the_next_installation() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    let generation = generated(&limits)?;
    fs::write(root.0.join("style.css"), b"  p { color: red }")?;
    let mut stage = host.stage_copies("out", &limits)?;
    stage.stage_file("style.css", "style.css", "assets/style.css", &NeverCancel)?;
    let first = b"p { color: red }";
    stage.replace_slot(0, first, &NeverCancel)?;
    assert_eq!(stage.read_slot(0, 100)?, first);
    let (_, inventory) = stage.install_and_clean(&generation, &[], &[], &NeverCancel, &NoFault)?;
    let receipt = inventory.installed.first().ok_or("missing receipt")?;
    let mut stage = host.stage_copies("out", &limits)?;
    assert!(stage.stage_installed(receipt, &NeverCancel)?);
    assert!(stage.read_slot(0, 1).is_err());
    assert_eq!(stage.read_slot(0, 100)?, first);
    let replacement = b"p{color:red}";
    stage.replace_slot(0, replacement, &NeverCancel)?;
    stage.retarget(0, "assets/next/style.css")?;
    assert_eq!(stage.read_slot(0, 100)?, replacement);
    assert_eq!(fs::read(root.0.join("out/assets/style.css"))?, first);
    stage.install(
        &generation,
        &[],
        std::slice::from_ref(receipt.binding()),
        &NeverCancel,
        &NoFault,
    )?;
    assert!(!root.0.join("out/assets/style.css").exists());
    assert_eq!(
        fs::read(root.0.join("out/assets/next/style.css"))?,
        replacement
    );
    Ok(())
}

#[test]
fn rejected_derived_output_bytes_never_commit_partials() -> Test {
    let b = derived_declaration("b", 32)?;
    let paths = BTreeMap::from(DERIVED_PATHS);
    for (bound, stream_bytes, output_bytes, spool_bytes, maximum) in [
        ("stream_bytes", 5, 32, 32, 32),
        ("output_bytes", 32, 9, 32, 32),
        ("spool_bytes", 32, 32, 9, 32),
        ("maximum_bytes", 32, 32, 32, 5),
    ] {
        let a = derived_declaration("a", maximum)?;
        let root = Root::new()?;
        let host = HostRoot::authorize(&root.0)?;
        let mut stage = host.stage_copies(
            "out",
            &Limits {
                stream_bytes,
                output_bytes,
                spool_bytes,
                ..Limits::bounded()
            },
        )?;
        {
            let mut sink = stage.output_sink(&paths, &NeverCancel);
            let a = a.with_view(|d| sink.begin(d)).map_err(sink_io)?;
            let b = b.with_view(|d| sink.begin(d)).map_err(sink_io)?;
            sink.write(a, b"abcd").map_err(sink_io)?;
            sink.write(b, b"efgh").map_err(sink_io)?;
            assert!(
                matches!(sink.write(a, b"ij"), Err(SinkError::LimitExceeded)),
                "{bound}"
            );
            assert!(matches!(sink.end(b), Err(SinkError::InvalidState)));
        }
        assert_eq!(stage.bindings(), &[]);
        assert_eq!(fs::read_dir(&stage.directory)?.count(), 1);
    }
    Ok(())
}

#[test]
fn derived_sink_enforces_stream_and_output_counts() -> Test {
    let a = derived_declaration("a", 32)?;
    let b = derived_declaration("b", 32)?;
    let paths = BTreeMap::from(DERIVED_PATHS);
    for (bound, limits, end_first) in [
        (
            "open_streams",
            Limits {
                open_streams: 2, // One input and one open generated output.
                ..Limits::bounded()
            },
            false,
        ),
        (
            "outputs",
            Limits {
                outputs: 1,
                ..Limits::bounded()
            },
            true,
        ),
        (
            "streams",
            Limits {
                streams: 1,
                ..Limits::bounded()
            },
            true,
        ),
    ] {
        let root = Root::new()?;
        let host = HostRoot::authorize(&root.0)?;
        let mut stage = host.stage_copies("out", &limits)?;
        {
            let mut sink = stage.output_sink(&paths, &NeverCancel);
            let first = a.with_view(|d| sink.begin(d)).map_err(sink_io)?;
            if end_first {
                sink.end(first).map_err(sink_io)?;
            }
            assert!(
                matches!(
                    b.with_view(|d| sink.begin(d)),
                    Err(SinkError::LimitExceeded)
                ),
                "{bound}"
            );
        }
        assert_eq!(stage.bindings(), &[], "{bound}");
        assert_eq!(fs::read_dir(&stage.directory)?.count(), 1);
    }
    Ok(())
}

#[test]
fn derived_sink_rejects_report_duplicate_and_undeclared_outputs() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    let a = derived_declaration("a", 32)?;
    let b = derived_declaration("b", 32)?;
    let paths = BTreeMap::from([("a", ("source-a", "assets/a"))]);
    let mut stage = host.stage_copies("report", &limits)?;
    {
        let mut sink = stage.output_sink(&paths, &NeverCancel);
        assert!(matches!(
            a.with_view(|d| sink.begin(&OutputDeclaration {
                kind: OutputDeclarationKind::Report,
                ..*d
            })),
            Err(SinkError::UndeclaredOutput)
        ));
    }
    let mut stage = host.stage_copies("undeclared", &limits)?;
    {
        let mut sink = stage.output_sink(&paths, &NeverCancel);
        assert!(matches!(
            b.with_view(|d| sink.begin(d)),
            Err(SinkError::UndeclaredOutput)
        ));
    }
    let mut stage = host.stage_copies("duplicate", &limits)?;
    let mut sink = stage.output_sink(&paths, &NeverCancel);
    let first = a.with_view(|d| sink.begin(d)).map_err(sink_io)?;
    sink.end(first).map_err(sink_io)?;
    assert!(matches!(
        a.with_view(|d| sink.begin(d)),
        Err(SinkError::DuplicateId)
    ));
    Ok(())
}

#[test]
fn cancelled_derived_sink_refuses_diagnostics_and_poisoned_stage_refuses_new_sink() -> Test {
    struct Cancel<'a>(&'a Cell<bool>);
    impl Cancellation for Cancel<'_> {
        fn is_cancelled(&self) -> bool {
            self.0.get()
        }
    }

    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let mut stage = host.stage_copies("out", &Limits::bounded())?;
    let paths = BTreeMap::from(DERIVED_PATHS);
    let a = derived_declaration("a", 32)?;
    let diagnostic = Diagnostic {
        code: &Id("copy-output"),
        severity: DiagnosticSeverity::Info,
        message: &Text("output started"),
        phase: DiagnosticPhase::Output,
        related_ids: &[],
        spans: &[],
        units: &[],
    };
    let cancelled = Cell::new(false);
    let cancel = Cancel(&cancelled);
    {
        let mut sink = stage.output_sink(&paths, &cancel);
        a.with_view(|d| sink.begin(d)).map_err(sink_io)?;
        cancelled.set(true);
        assert!(matches!(
            sink.diagnostic(&diagnostic),
            Err(SinkError::Cancelled)
        ));
        cancelled.set(false);
        assert!(matches!(
            sink.diagnostic(&diagnostic),
            Err(SinkError::InvalidState)
        ));
    }
    {
        let mut sink = stage.output_sink(&paths, &NeverCancel);
        assert!(matches!(
            a.with_view(|d| sink.begin(d)),
            Err(SinkError::InvalidState)
        ));
    }
    assert_eq!(fs::read_dir(&stage.directory)?.count(), 1);
    Ok(())
}

#[test]
fn clean_slots_removes_leftover_partial() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    let stage = host.stage_copies("out", &limits)?;
    let partial = stage.directory.join("0.partial");
    fs::write(&partial, b"unfinished")?;
    super::clean_slots(&stage.directory, &limits)?;
    assert!(!partial.try_exists()?);
    assert!(stage.directory.join(super::DIRECTORY_MARKER).is_file());
    Ok(())
}

fn failed_derived_invocation_rolls_back(drop_pending: bool) -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits {
        output_bytes: 9,
        ..Limits::bounded()
    };
    let mut stage = host.stage_copies("out", &limits)?;
    fs::write(root.0.join("original"), b"prior")?;
    let original = stage
        .stage_file("original", "original", "original", &NeverCancel)?
        .clone();
    let metadata_bytes = stage.metadata_bytes;
    let first_slot = stage.slot(0);
    let derived_slot = stage.slot(1);
    let a = derived_declaration("a", 32)?;
    let b = derived_declaration("b", 32)?;
    let paths = BTreeMap::from(DERIVED_PATHS);
    {
        let mut sink = stage.output_sink(&paths, &NeverCancel);
        let a = a.with_view(|d| sink.begin(d)).map_err(sink_io)?;
        sink.write(a, b"abcd").map_err(sink_io)?;
        sink.end(a).map_err(sink_io)?;
        assert_eq!(fs::read(&derived_slot)?, b"abcd");
        let b = b.with_view(|d| sink.begin(d)).map_err(sink_io)?;
        sink.write(b, b"efgh").map_err(sink_io)?;
        if !drop_pending {
            assert!(matches!(
                sink.write(b, b"ij"),
                Err(SinkError::LimitExceeded)
            ));
        }
    }

    let bindings = stage.bindings().to_vec();
    let slots = stage.slots.len();
    let remaining_metadata = stage.metadata_bytes;
    let derived_slot_exists = derived_slot.try_exists()?;
    let entries = fs::read_dir(&stage.directory)?.count();
    assert_eq!(fs::read(first_slot)?, b"prior");
    let install = stage.install(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault);
    assert!(
        matches!(&install, Err(e) if e.code == "copy_stage"),
        "install should refuse: {install:?}; bindings: {bindings:?}; derived slot exists: {derived_slot_exists}"
    );
    assert_eq!(bindings, [original]);
    assert_eq!(slots, 1);
    assert_eq!(remaining_metadata, metadata_bytes);
    assert!(!derived_slot_exists);
    assert_eq!(entries, 2);
    assert!(!root.0.join("out/assets/a").try_exists()?);
    Ok(())
}

#[test]
fn rejected_derived_invocation_rolls_back_ended_streams() -> Test {
    failed_derived_invocation_rolls_back(false)
}

#[test]
fn dropped_derived_invocation_rolls_back_ended_streams() -> Test {
    failed_derived_invocation_rolls_back(true)
}

#[test]
fn interleaved_derived_slots_commit_in_close_order() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    let mut stage = host.stage_copies("out", &limits)?;
    fs::write(root.0.join("original"), b"original")?;
    stage.stage_file("original", "original", "original", &NeverCancel)?;
    let a = derived_declaration("a", 32)?;
    let b = derived_declaration("b", 32)?;
    let paths = BTreeMap::from(DERIVED_PATHS);
    {
        let mut sink = stage.output_sink(&paths, &NeverCancel);
        let a = a.with_view(|d| sink.begin(d)).map_err(sink_io)?;
        let b = b.with_view(|d| sink.begin(d)).map_err(sink_io)?;
        sink.write(a, b"left ").map_err(sink_io)?;
        sink.write(b, b"right").map_err(sink_io)?;
        sink.end(b).map_err(sink_io)?;
        sink.write(a, b"side").map_err(sink_io)?;
        sink.end(a).map_err(sink_io)?;
    }
    for (index, (destination, content)) in [
        ("assets/b", b"right".as_slice()),
        ("assets/a", b"left side"),
    ]
    .into_iter()
    .enumerate()
    {
        let binding = stage
            .bindings()
            .get(index + 1)
            .ok_or("missing derived binding")?;
        assert_eq!(binding.destination, destination);
        assert_eq!(binding.sha256, regen_core::sha256(content));
        assert_eq!(binding.length, content.len() as u64);
        assert_eq!(fs::read(stage.slot(index + 1))?, content);
    }
    Ok(())
}

#[test]
fn copies_install_beyond_the_generated_budget_and_do_not_become_artifacts() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let mut limits = Limits::bounded();
    limits.stream_bytes = 16;
    limits.output_bytes = 16;
    limits.spool_bytes = 8192;
    let bytes = vec![37; 192 * 1024 + 17];
    fs::write(root.0.join("source"), &bytes)?;
    fs::write(root.0.join("empty"), [])?;
    let mut stage = host.stage_copies("out", &limits)?;
    stage.stage_file("empty", "empty", "empty", &NeverCancel)?;
    let copy = stage.stage_file("source", "source", "media", &NeverCancel)?;
    assert_eq!(copy.sha256, regen_core::sha256(&bytes));
    assert_eq!(copy.length, bytes.len() as u64);
    stage.retarget(1, "assets/media")?;
    let generation = generated(&limits)?;
    assert!(generation.outputs().is_empty());
    assert_eq!(generation.custody().retained_bytes()?, 0);
    assert_eq!(
        stage
            .install(&generation, &[], &[], &NeverCancel, &NoFault)?
            .outcome,
        InstallOutcome::New
    );
    host.recover("out", RecoveryAction::Cleanup, &limits)?;
    assert_eq!(fs::read(root.0.join("out/assets/media"))?, bytes);
    assert_eq!(fs::metadata(root.0.join("out/empty"))?.len(), 0);
    let error = host
        .capture("source", limits.stream_bytes)
        .err()
        .ok_or("parsed input accepted")?;
    for s in [
        "source",
        "input capture",
        "host capture length",
        "196625",
        "allowed 16",
        "reduce",
    ] {
        assert!(error.message.contains(s));
    }
    let reread = fs::read(root.0.join("out/assets/media"))?;
    let profile =
        regen_core::BindingStorage::new("parsed", "1.0.0", regen_core::sha256(b"parsed"))?;
    let parsed = regen_core::ArtifactStorage::capture(
        "video",
        "input",
        "application/octet-stream",
        profile,
        &reread,
    )?;
    let sources = BTreeMap::from([("video".into(), "out/assets/media".into())]);
    let error = parsed
        .with_view(|a| host.open_build_inputs(&[a], &sources, &limits))
        .err()
        .ok_or("accepted oversized parser stream")?;
    assert!(
        error
            .message
            .contains("video: parsed input admission: stream_bytes: observed 196625, allowed 16")
    );
    Ok(())
}

#[test]
fn standalone_stream_needs_only_the_destination() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let mut limits = Limits::bounded();
    limits.open_streams = 1;
    let mut stage = host.stage_copies("out", &limits)?;
    let binding = stage.stage_stream("input", "data", None, &NeverCancel, |writer| {
        #[cfg(unix)]
        let opens = super::meter::SPACE_OPENS.get();
        writer.write_all(b"data").map_err(super::io_error)?;
        writer.flush().map_err(super::io_error)?;
        #[cfg(unix)]
        assert_eq!(super::meter::SPACE_OPENS.get(), opens);
        Ok(())
    })?;
    assert_eq!(binding.sha256, regen_core::sha256(b"data"));
    Ok(())
}

#[test]
fn copy_counts_data_handles_before_opening_a_source() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let mut limits = Limits::bounded();
    limits.open_streams = 1;
    let mut stage = host.stage_copies("out", &limits)?;
    assert_eq!(stage.remaining_limits().open_streams, 0);
    let declare = |id| {
        crate::DeclarationStorage::new(
            id,
            "primary",
            "text/plain",
            regen_core::BindingStorage::new("text", "1.0.0", crate::PROFILES_SHA256)?,
            4096,
        )
    };
    let error = stage
        .stage_file("absent", "video", "assets/video", &NeverCancel)
        .err()
        .ok_or("accepted too few handles")?;
    assert!(
        error
            .message
            .contains("assets/video: copy staging: open_streams: observed 2, allowed 1")
    );
    drop(stage);
    limits.open_streams = 2;
    let stage = host.stage_copies("out", &limits)?;
    let declarations = [declare("first")?, declare("second")?];
    let mut sink = StagingSink::new(&declarations, &stage.remaining_limits())?;
    let [first, second] = &declarations;
    assert!(first.with_view(|d| sink.begin(d)).is_ok());
    assert!(matches!(
        second.with_view(|d| sink.begin(d)),
        Err(SinkError::LimitExceeded)
    ));
    drop(stage);
    fs::write(root.0.join("small"), b"ok")?;
    for handles in [2, 3, 4] {
        limits.open_streams = handles;
        let mut stage = host.stage_copies("out", &limits)?;
        stage.stage_file("small", "small", "small", &NeverCancel)?;
        let reserved = 1 + u64::from(
            handles >= 4 && super::platform::filesystem_sync_handle(&root.0).is_some(),
        );
        assert_eq!(stage.remaining_limits().open_streams, handles - reserved);
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Change {
    Truncate,
    Rewrite,
    Cancel,
}
struct DuringCopy<'a> {
    path: &'a Path,
    action: Change,
    calls: Cell<usize>,
    changed: Cell<bool>,
    #[cfg(windows)]
    write_denied: Cell<bool>,
}
impl Cancellation for DuringCopy<'_> {
    fn is_cancelled(&self) -> bool {
        let n = self.calls.get();
        self.calls.set(n + 1);
        if n != 2 {
            return false;
        }
        let result = match self.action {
            Change::Cancel => return true,
            Change::Truncate => fs::File::options()
                .write(true)
                .open(self.path)
                .and_then(|f| f.set_len(1)),
            Change::Rewrite => fs::write(self.path, vec![23; 192 * 1024]),
        };
        self.changed.set(result.is_ok());
        #[cfg(windows)]
        self.write_denied
            .set(result.is_err_and(|e| e.raw_os_error() == Some(32)));
        false
    }
}
#[test]
fn changed_short_and_cancelled_sources_do_not_replace_the_old_file() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let source = root.0.join("source");
    fs::create_dir(root.0.join("out"))?;
    fs::write(root.0.join("out/video"), b"last good")?;
    for action in [Change::Truncate, Change::Rewrite, Change::Cancel] {
        fs::write(&source, vec![19; 192 * 1024])?;
        let cancel = DuringCopy {
            path: &source,
            action,
            calls: Cell::new(0),
            changed: Cell::new(false),
            #[cfg(windows)]
            write_denied: Cell::new(false),
        };
        let mut stage = host.stage_copies("out", &Limits::bounded())?;
        let result = stage.stage_file("source", "movie", "video", &cancel);
        #[cfg(windows)]
        if cancel.write_denied.get() {
            assert_eq!(result?.sha256, regen_core::sha256(&vec![19; 192 * 1024]));
            assert_eq!(fs::read(root.0.join("out/video"))?, b"last good");
            continue;
        }
        let error = result.err().ok_or("accepted changed source")?;
        if matches!(action, Change::Cancel) {
            assert_eq!(error.disposition, Disposition::Cancelled);
        } else {
            assert!(cancel.changed.get());
            assert_eq!(error.code, "changed_source");
        }
        assert_eq!(stage.bindings(), []);
        assert!(
            stage
                .install(
                    &generated(&Limits::bounded())?,
                    &[],
                    &[],
                    &NeverCancel,
                    &NoFault
                )
                .is_err()
        );
        assert_eq!(fs::read(root.0.join("out/video"))?, b"last good");
    }
    Ok(())
}

struct Stop {
    point: InstallPoint,
    skip: Cell<usize>,
}
impl InstallHooks for Stop {
    fn at(&self, point: InstallPoint) -> std::io::Result<()> {
        if self.point == point
            && self.skip.get() == 0
            && std::env::var_os("REGEN_COPY_CRASH_CHILD").is_some()
        {
            #[cfg(unix)]
            {
                let status = std::process::Command::new("kill")
                    .args(["-KILL", &std::process::id().to_string()])
                    .status()?;
                // On macOS, kill can return before XNU delivers SIGKILL to this process.
                // Give the pending signal time to terminate us before the fallback exit.
                if status.success() {
                    for _ in 0..200 {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                }
            }
            std::process::exit(91);
        }
        if self.point == point {
            if self.skip.get() == 0 {
                return Err(std::io::Error::other("interruption"));
            }
            self.skip.set(self.skip.get() - 1);
        }
        Ok(())
    }
}
#[test]
fn restart_verifies_every_adopted_file_and_never_finishes_a_partial_stage() -> Test {
    let points = [
        InstallPoint::AfterJournalCreate,
        InstallPoint::BeforeStageFile,
        InstallPoint::AfterStageSync,
        InstallPoint::AfterOldRename,
        InstallPoint::BeforeAdoptionSync,
        InstallPoint::AfterNewRename,
        InstallPoint::BeforeParentSync,
        InstallPoint::BeforeReadback,
        InstallPoint::BeforeCleanup,
    ];
    if let Some(path) = std::env::var_os("REGEN_COPY_CRASH_CHILD") {
        let limits = Limits::bounded();
        let host = HostRoot::authorize(Path::new(&path))?;
        let mut stage = host.stage_copies("out", &limits)?;
        stage.stage_file("source", "one", "first", &NeverCancel)?;
        stage.stage_file("source", "two", "nested/second", &NeverCancel)?;
        let point = points
            .into_iter()
            .find(|p| Some(format!("{p:?}")) == std::env::var("REGEN_COPY_POINT").ok())
            .ok_or("unknown interruption")?;
        stage.install(
            &generated(&limits)?,
            &[],
            &[],
            &NeverCancel,
            &Stop {
                point,
                skip: Cell::new(std::env::var("REGEN_COPY_SKIP")?.parse()?),
            },
        )?;
        return Err("interruption hook did not fire".into());
    }
    for (point, skip) in [
        (InstallPoint::AfterJournalCreate, 0),
        (InstallPoint::BeforeStageFile, 0),
        (InstallPoint::BeforeStageFile, 1),
        (InstallPoint::BeforeAdoptionSync, 0),
        (InstallPoint::AfterStageSync, 0),
        (InstallPoint::AfterOldRename, 0),
        (InstallPoint::AfterNewRename, 0),
        (InstallPoint::BeforeParentSync, 0),
        (InstallPoint::BeforeReadback, 0),
        (InstallPoint::BeforeCleanup, 0),
    ] {
        let root = Root::new()?;
        let limits = Limits::bounded();
        fs::write(root.0.join("source"), b"new")?;
        fs::create_dir(root.0.join("out"))?;
        fs::write(root.0.join("out/first"), b"old")?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "host::copies::install_tests::restart_verifies_every_adopted_file_and_never_finishes_a_partial_stage"])
            .env("REGEN_COPY_CRASH_CHILD", &root.0).env("REGEN_COPY_POINT",format!("{point:?}")).env("REGEN_COPY_SKIP",skip.to_string()).status()?;
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(status.signal(), Some(9));
        }
        #[cfg(not(unix))]
        assert_eq!(status.code(), Some(91));
        assert!(root.0.join(".regen-stage-out.copies").is_dir());
        let host = HostRoot::authorize(&root.0)?;
        if point == InstallPoint::BeforeStageFile {
            assert!(
                host.recover("out", RecoveryAction::FinishNew, &limits)
                    .is_err()
            );
        }
        if point == InstallPoint::AfterOldRename {
            host.recover("out", RecoveryAction::FinishNew, &limits)?;
        }
        let completed = host.recover("out", RecoveryAction::Cleanup, &limits)?;
        let new = !matches!(
            point,
            InstallPoint::AfterJournalCreate
                | InstallPoint::BeforeStageFile
                | InstallPoint::BeforeAdoptionSync
                | InstallPoint::AfterStageSync
        );
        assert!(completed.synchronized && !completed.cleanup_pending);
        assert!(!root.0.join(".regen-stage-out.copies").exists());
        assert_eq!(root.0.join("out/nested/second").exists(), new);
        assert_eq!(
            fs::read(root.0.join("out/first"))?,
            if new { b"new" } else { b"old" }
        );
    }
    Ok(())
}

#[test]
fn reuse_never_aliases_installed_bytes_and_rejects_a_corrupt_object() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    let binding = CopyBinding::new(
        "video".into(),
        5,
        regen_core::sha256(b"movie"),
        "movie".into(),
    )?;
    fs::create_dir(root.0.join("cache"))?;
    let object = root.0.join("cache").join(&binding.sha256);
    fs::write(&object, b"movie")?;
    let mut stage = host.stage_copies("out", &limits)?;
    let cloned = super::platform::try_clone(&fs::File::open(&object)?, &root.0.join("probe"))?;
    assert_eq!(
        stage.stage_object("cache", &binding, &NeverCancel)?,
        if cloned {
            super::ReuseMethod::Cloned
        } else {
            super::ReuseMethod::Streamed
        }
    );
    assert_eq!(
        stage
            .install(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)?
            .outcome,
        InstallOutcome::New
    );
    host.recover("out", RecoveryAction::Cleanup, &limits)?;
    fs::write(object, b"wrong")?;
    assert_eq!(fs::read(root.0.join("out/video"))?, b"movie");
    let mut stage = host.stage_copies("out", &limits)?;
    assert!(stage.stage_object("cache", &binding, &NeverCancel).is_err());
    assert_eq!(stage.bindings(), []);
    Ok(())
}

fn fixture_generation(
    path: &Path,
    limits: &Limits,
    edit: Option<&CopyBinding>,
    destinations: &mut Vec<(String, String)>,
) -> Result<AcceptedGeneration, Box<dyn std::error::Error>> {
    let Some(edit) = edit else {
        return Ok(generated(limits)?);
    };
    let decl = crate::DeclarationStorage::new(
        "edit",
        "primary",
        "text/plain",
        regen_core::BindingStorage::new("text", "1.0.0", crate::PROFILES_SHA256)?,
        4096,
    )?;
    let mut sink = StagingSink::new(std::slice::from_ref(&decl), limits)?;
    let handle = decl
        .with_view(|d| sink.begin(d))
        .map_err(|e| format!("begin edit: {e:?}"))?;
    sink.write(handle, &fs::read(path.join("edit"))?)
        .map_err(|e| format!("write edit: {e:?}"))?;
    sink.end(handle).map_err(|e| format!("end edit: {e:?}"))?;
    destinations.push(("edit".into(), edit.destination.clone()));
    Ok(sink.finish("edit")?)
}

// Disk-backed measurement fixtures carry independent expected digests. Nothing large
// is constructed in the measured process or placed in the system temp directory.
fn disk_fixture(large: bool) -> Test {
    let path = PathBuf::from(
        std::env::var_os("REGEN_COPY_FIXTURE")
            .ok_or("set REGEN_COPY_FIXTURE to the prepared on-disk fixture")?,
    );
    let bindings: Vec<CopyBinding> =
        serde_json::from_slice(&fs::read(path.join("bindings.json"))?)?;
    assert_eq!(bindings.iter().any(|b| b.length > 1 << 30), large);
    let host = HostRoot::authorize(&path)?;
    let limits = Limits::bounded();
    let mut stage = host.stage_copies("out", &limits)?;
    let reuse = path.join("previous.json").exists();
    let previous: Vec<CopyBinding> = if reuse {
        serde_json::from_slice(&fs::read(path.join("previous.json"))?)?
    } else {
        Vec::new()
    };
    let mut receipts: Vec<super::InstalledCopy> = if reuse {
        serde_json::from_slice(&fs::read(path.join("installed.json"))?)?
    } else {
        Vec::new()
    };
    stage.witness_inventory(receipts.iter_mut());
    let mut destinations = Vec::new();
    let generation = fixture_generation(
        &path,
        &stage.remaining_limits(),
        bindings.iter().find(|b| b.resource == "edit"),
        &mut destinations,
    )?;
    let start = std::time::Instant::now();
    for binding in &bindings {
        if binding.resource == "edit" {
            continue;
        }
        if binding.length > limits.stream_bytes {
            let refusal = host
                .capture(&binding.resource, limits.stream_bytes)
                .err()
                .ok_or("oversized parsed input accepted")?;
            assert!(refusal.message.contains("host capture length"));
            assert!(refusal.message.contains(&binding.resource));
        }
        if reuse {
            let old = receipts
                .iter()
                .find(|r| r.binding == *binding)
                .ok_or("missing previous receipt")?;
            assert!(stage.stage_installed(old, &NeverCancel)?);
        } else {
            assert_eq!(
                stage.stage_file(
                    &binding.resource,
                    &binding.resource,
                    &binding.destination,
                    &NeverCancel
                )?,
                binding
            );
        }
    }
    assert!(
        stage
            .bindings()
            .iter()
            .eq(bindings.iter().filter(|b| b.resource != "edit"))
    );
    let stage_seconds = start.elapsed().as_secs_f64();
    let install_start = std::time::Instant::now();
    let (result, report) = stage.install_and_clean(
        &generation,
        &destinations,
        &previous,
        &NeverCancel,
        &NoFault,
    )?;
    record_fixture(
        &path,
        &result,
        &report,
        stage_seconds,
        install_start.elapsed().as_secs_f64(),
    )
}

fn record_fixture(
    path: &Path,
    result: &crate::host::InstallObservation,
    report: &super::CopyReport,
    stage_seconds: f64,
    install_seconds: f64,
) -> Test {
    fs::write(
        path.join("profile.json"),
        serde_json::to_vec(&(
            stage_seconds,
            install_seconds,
            report.read,
            report.recognized,
            report.cloned,
            report.streamed,
            report.renamed,
            READ_TIME.get().as_secs_f64(),
            WRITE_TIME.get().as_secs_f64(),
            HASH_TIME.get().as_secs_f64(),
            super::meter::WRITEBACK.get(),
            super::meter::STREAM_TIME.get().as_secs_f64(),
            super::meter::ADVISE_TIME.get().as_secs_f64(),
        ))?,
    )?;
    let expected = if path.join("expect-unchanged").exists() {
        InstallOutcome::Unchanged
    } else {
        InstallOutcome::New
    };
    assert_eq!(result.outcome, expected, "{result:?}");
    assert!(result.synchronized && result.recovery.is_none());
    fs::write(
        path.join("installed.json"),
        serde_json::to_vec(
            &report
                .installed
                .iter()
                .chain(&report.generated)
                .collect::<Vec<_>>(),
        )?,
    )?;
    fs::write(
        path.join("counts.json"),
        serde_json::to_vec(&super::meter::counts())?,
    )?;
    Ok(())
}
#[test]
#[ignore = "requires prepared files on a disk filesystem"]
fn measured_files() -> Test {
    disk_fixture(false)
}
#[test]
#[ignore = "requires an independently digested disk fixture larger than 1 GiB"]
fn file_above_one_gib() -> Test {
    disk_fixture(true)
}

mod custody;
mod edges;
