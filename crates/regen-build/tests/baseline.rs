// SPDX-License-Identifier: Apache-2.0
use regen_build::{
    DeclarationStorage, StagingSink,
    baseline::extract_text,
    host::{
        HostRoot, InstallHooks, InstallOutcome, InstallPoint, RecoveryAction, validate_destinations,
    },
    operations,
};
use regen_core::{
    BindingStorage, OutputSink,
    contracts::{BuildNodeKind, Limits},
    sha256,
};
use regen_formats::json::Document;
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

fn native_identity() -> regen_build::ExecutionIdentity<'static> {
    static PACKAGE: std::sync::LazyLock<regen_build::PackageIdentity> =
        std::sync::LazyLock::new(|| {
            let executable = std::env::current_exe().unwrap();
            HostRoot::authorize(executable.parent().unwrap())
                .unwrap()
                .observe_package(
                    executable.file_name().unwrap().to_str().unwrap(),
                    Limits::bounded().stream_bytes,
                    &regen_core::NeverCancel,
                )
                .unwrap()
        });
    static DESCRIPTOR: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
        regen_build::json::with_descriptor(&PACKAGE, |d| {
            regen_build::descriptor_json(d, Limits::bounded().control_bytes)
        })
        .unwrap()
    });
    static RUNTIME: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
        serde_json::to_vec(&serde_json::json!({"compiled_package_sha256":PACKAGE.sha256(),"runtime_custody":"not_independently_qualified","isolation":"trusted_in_process"})).unwrap()
    });
    regen_build::ExecutionIdentity {
        adapter_id: "regen-build",
        version: env!("CARGO_PKG_VERSION"),
        package: &PACKAGE,
        descriptor: &DESCRIPTOR,
        runtime_closure: &RUNTIME,
    }
}

fn transform(input: &[u8], config: &[u8], kind: BuildNodeKind) -> (Vec<u8>, usize, usize) {
    let limits = Limits::bounded();
    let input = Document::parse(input, &limits).unwrap();
    let config = Document::parse(config, &limits).unwrap();
    let transformed = operations::apply(
        kind,
        &[("source", "input", input.root())],
        &BTreeMap::new(),
        config.root(),
        &limits,
    )
    .unwrap();
    let mut output = Vec::new();
    transformed
        .value
        .write_json(&mut output, limits.output_bytes)
        .unwrap();
    (
        output,
        transformed.selected_occurrences.len(),
        transformed.excluded_occurrences.len(),
    )
}
#[test]
fn select_keeps_false_null_and_exact_number_and_records_exclusion() {
    let (output,selected,excluded) = transform(br#"{"f":false,"n":null,"v":9007199254740993,"discard":"x"}"#,br#"{"format":"regen.select-config/1","paths":[[{"kind":"key","key":"f"}],[{"kind":"key","key":"n"}],[{"kind":"key","key":"v"}]],"missing":"reject"}"#,BuildNodeKind::Select);
    assert_eq!(output, b"[false,null,9007199254740993]");
    assert_eq!(selected, 3);
    assert_eq!(excluded, 2);
}
#[test]
fn project_distinguishes_omission_and_null() {
    let (output,_,_) = transform(br#"{"v":null,"other":false}"#,br#"{"format":"regen.project-config/1","fields":[{"name":"present","source":[{"kind":"key","key":"v"}],"missing":"reject"},{"name":"omitted","source":[{"kind":"key","key":"absent"}],"missing":"omit_with_disposition"}],"unselected":"explicit_exclusion"}"#,BuildNodeKind::Project);
    assert_eq!(output, br#"{"present":null}"#);
}
#[test]
fn rename_nested_value_without_changing_number_spelling() {
    let (output,_,_) = transform(br#"{"inner":{"old":1.00e+2},"keep":false}"#,br#"{"format":"regen.rename-config/1","at":[{"kind":"key","key":"inner"}],"fields":[{"source":"old","destination":"new"}],"collision":"reject"}"#,BuildNodeKind::Rename);
    assert_eq!(output, br#"{"inner":{"new":1.00e+2},"keep":false}"#);
}
#[test]
fn duplicate_projection_and_rename_collisions_reject() {
    let limits = Limits::bounded();
    let input = Document::parse(br#"{"a":false,"b":null}"#, &limits).unwrap();
    for (kind,config) in [(BuildNodeKind::Project,br#"{"format":"regen.project-config/1","fields":[{"name":"x","source":[],"missing":"reject"},{"name":"x","source":[],"missing":"reject"}],"unselected":"explicit_exclusion"}"#.as_slice()),(BuildNodeKind::Rename,br#"{"format":"regen.rename-config/1","at":[],"fields":[{"source":"a","destination":"b"}],"collision":"reject"}"#)] {
        let config = Document::parse(config,&limits).unwrap(); assert!(operations::apply(kind,&[("source","input",input.root())],&BTreeMap::new(),config.root(),&limits).is_err());
    }
}
#[test]
fn collect_keeps_equal_byte_occurrences_distinct() {
    let limits = Limits::bounded();
    let a = Document::parse(b"[false,null]", &limits).unwrap();
    let b = Document::parse(b"[false,null]", &limits).unwrap();
    let config = Document::parse(br#"{"format":"regen.collect-config/1","input_roles":["row"],"order":"invocation_input_order","flatten":"one_sequence_level","missing":"reject"}"#,&limits).unwrap();
    let transformed = operations::apply(
        BuildNodeKind::Collect,
        &[("a", "row", a.root()), ("b", "row", b.root())],
        &BTreeMap::new(),
        config.root(),
        &limits,
    )
    .unwrap();
    let mut output = Vec::new();
    transformed
        .value
        .write_json(&mut output, limits.output_bytes)
        .unwrap();
    assert_eq!(output, b"[false,null,false,null]");
    assert_eq!(transformed.sources, vec!["a", "b"]);
    assert_eq!(transformed.selected_occurrences.len(), 6);
    assert_ne!(
        transformed.selected_occurrences[0].source,
        transformed.selected_occurrences[3].source
    );
}
#[test]
fn stable_exact_order_keeps_equal_key_record_order() {
    let config = format!(
        r#"{{"format":"regen.order-config/1","keys":[{{"path":[{{"kind":"key","key":"key"}}],"direction":"ascending","missing":"last","nulls":"first","comparison":{{"id":"json-rfc8259-unique-utf8","version":"1.0.0","sha256":"{}"}}}}],"stable":true}}"#,
        regen_build::PROFILES_SHA256
    );
    let (output,_,_) = transform(br#"[{"key":9007199254740993,"id":"large"},{"key":2,"id":"a"},{"key":2.0,"id":"b"},{"key":null},{"other":false}]"#,config.as_bytes(),BuildNodeKind::Order);
    assert_eq!(output,br#"[{"key":null},{"key":2,"id":"a"},{"key":2.0,"id":"b"},{"key":9007199254740993,"id":"large"},{"other":false}]"#);
}
#[test]
fn index_groups_duplicates_in_occurrence_order() {
    let (output,_,_) = transform(br#"[{"k":"x","v":false},{"k":"x","v":null},{"k":"y","v":0}]"#,br#"{"format":"regen.index-config/1","key":[{"kind":"key","key":"k"}],"duplicate":"ordered_group","missing":"reject"}"#,BuildNodeKind::Index);
    assert_eq!(
        output,
        br#"{"x":[{"k":"x","v":false},{"k":"x","v":null}],"y":[{"k":"y","v":0}]}"#
    );
}
#[test]
fn resolve_is_explicit_and_missing_resources_reject() {
    let limits = Limits::bounded();
    let resource = Document::parse(br#"{"v":false}"#, &limits).unwrap();
    let config = Document::parse(br#"{"format":"regen.resolve-config/1","references":[{"reference_id":"selected","artifact_id":"data","path":[{"kind":"key","key":"v"}]}],"missing":"reject","cycles":"reject"}"#,&limits).unwrap();
    assert!(
        operations::apply(
            BuildNodeKind::Resolve,
            &[],
            &BTreeMap::new(),
            config.root(),
            &limits
        )
        .is_err()
    );
    let resources = BTreeMap::from([("data", resource.root())]);
    let transformed = operations::apply(
        BuildNodeKind::Resolve,
        &[],
        &resources,
        config.root(),
        &limits,
    )
    .unwrap();
    let mut output = Vec::new();
    transformed
        .value
        .write_json(&mut output, limits.output_bytes)
        .unwrap();
    assert_eq!(output, br#"{"selected":false}"#);
}
fn declaration(id: &str, media: &str, maximum: u64) -> DeclarationStorage {
    let profile = if media == "text/plain" {
        "asset-inventory-and-opaque-copy"
    } else {
        "json-rfc8259-unique-utf8"
    };
    DeclarationStorage::new(
        id,
        "primary",
        media,
        BindingStorage::new(profile, "1.0.0", regen_build::PROFILES_SHA256).unwrap(),
        maximum,
    )
    .unwrap()
}
fn generation() -> regen_build::AcceptedGeneration {
    let declarations = [declaration("result", "application/json", 1024)];
    let mut sink = StagingSink::new(&declarations, &Limits::bounded()).unwrap();
    let handle = declarations[0].with_view(|d| sink.begin(d)).unwrap();
    sink.write(handle, b"{\"n\":9007199254740993}").unwrap();
    sink.end(handle).unwrap();
    sink.finish("regression").unwrap()
}
#[test]
fn sink_never_accepts_partial_or_poisoned_output() {
    let declarations = [declaration("result", "application/json", 1)];
    let mut sink = StagingSink::new(&declarations, &Limits::bounded()).unwrap();
    let handle = declarations[0].with_view(|d| sink.begin(d)).unwrap();
    assert!(sink.write(handle, b"false").is_err());
    assert!(sink.end(handle).is_err());
    assert!(sink.finish("regression").is_err());
    let sink = StagingSink::new(&declarations, &Limits::bounded()).unwrap();
    assert!(sink.finish("regression").is_err());
    let mut sink = StagingSink::new(&declarations, &Limits::bounded()).unwrap();
    let handle = declarations[0].with_view(|d| sink.begin(d)).unwrap();
    sink.write(handle, b"0").unwrap();
    sink.end(handle).unwrap();
    assert!(declarations[0].with_view(|d| sink.begin(d)).is_err());
    assert!(sink.finish("regression").is_err());
}
#[test]
fn text_extraction_decodes_string_and_rejects_nonstring() {
    let limits = Limits::bounded();
    let input = Document::parse(br#"{"text":"a\r\n\ud83d\ude00","false":false}"#, &limits).unwrap();
    let path = Document::parse(br#"[{"kind":"key","key":"text"}]"#, &limits).unwrap();
    let declaration_bytes = serde_json::to_vec(&declaration("text", "text/plain", 1024)).unwrap();
    let declaration_document = Document::parse(&declaration_bytes, &limits).unwrap();
    let extraction = extract_text(
        &input,
        &path,
        &declaration_document,
        "regression",
        &native_identity(),
        &limits,
    )
    .unwrap();
    assert_eq!(
        extraction
            .generation
            .get("text")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        "a\r\n😀".as_bytes()
    );
    assert_eq!(extraction.selection.source_sha256, input.digest());
    extraction.closure.with_resources(|resources| {
        let declaration = resources
            .resources
            .iter()
            .find(|r| r.artifact.role.0 == "output-declaration")
            .unwrap();
        assert_eq!(declaration.artifact.sha256.0, declaration_document.digest());
        assert_eq!(
            regen_build::resource_closure_sha256(resources).unwrap(),
            resources.closure_sha256.0
        );
    });
    let path = Document::parse(br#"[{"kind":"key","key":"false"}]"#, &limits).unwrap();
    let failure = extract_text(
        &input,
        &path,
        &declaration_document,
        "regression",
        &native_identity(),
        &limits,
    )
    .err()
    .expect("nonstring extraction must fail");
    assert_eq!(
        failure.error.disposition,
        regen_core::contracts::Disposition::InvalidInput
    );
    assert_eq!(failure.to_string(), failure.error.to_string());
    assert_eq!(
        std::error::Error::source(&failure).unwrap().to_string(),
        failure.error.to_string()
    );
    failure.provider_diagnostics.with_records(|records| {
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].stage, "provider_operation");
        assert_eq!(records[0].request_id, "regression");
        let cause: serde_json::Value =
            serde_json::from_str(records[0].diagnostics[0].get()).unwrap();
        assert_eq!(cause["severity"], "error");
        assert!(cause["message"].as_str().unwrap().contains("string"));
    });
    let mut too_small = limits;
    too_small.resources = 1;
    let rejected = extract_text(
        &input,
        &path,
        &declaration_document,
        "pre-provider",
        &native_identity(),
        &too_small,
    )
    .err()
    .expect("pre-provider bound");
    assert_eq!(
        rejected.error.disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
    assert!(
        rejected.provider_diagnostics.is_empty(),
        "never reuse previous helper observations"
    );
}

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-b01-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct Fail(InstallPoint);
impl InstallHooks for Fail {
    fn at(&self, p: InstallPoint) -> std::io::Result<()> {
        if p == self.0 {
            Err(std::io::Error::other(
                "injected installation boundary failure",
            ))
        } else {
            Ok(())
        }
    }
}
#[test]
fn portable_paths_reject_case_prefix_reserved_and_duplicate_outputs() {
    for paths in [
        vec![("a".into(), "A.json".into()), ("b".into(), "a.json".into())],
        vec![("a".into(), "dir".into()), ("b".into(), "dir/file".into())],
        vec![("a".into(), "NUL.txt".into())],
        vec![("a".into(), "../escape".into())],
        vec![("a".into(), "file".into()), ("a".into(), "other".into())],
    ] {
        assert!(validate_destinations(&paths).is_err());
    }
}
#[test]
fn complete_install_host_hashes_every_file_and_detects_tamper() {
    let directory = Directory::new();
    let root = HostRoot::authorize(&directory.0).unwrap();
    let generation = generation();
    let destinations = vec![("result".into(), "nested/result.json".into())];
    let installed = root
        .install(&generation, &destinations, "out", &Limits::bounded())
        .unwrap();
    assert_eq!(installed.outcome, InstallOutcome::New);
    assert!(installed.synchronized);
    assert_eq!(
        sha256(&fs::read(directory.0.join("out/nested/result.json")).unwrap()),
        generation.get("result").unwrap().metadata.digest()
    );
    let observed = root
        .recover("out", RecoveryAction::Observe, &Limits::bounded())
        .unwrap();
    assert_eq!(observed.outcome, InstallOutcome::New);
    fs::write(directory.0.join("out/nested/result.json"), b"tampered").unwrap();
    assert_eq!(
        root.recover("out", RecoveryAction::Observe, &Limits::bounded())
            .unwrap()
            .outcome,
        InstallOutcome::Uncertain
    );
    assert!(
        root.recover("out", RecoveryAction::Cleanup, &Limits::bounded())
            .is_err()
    );
}
#[test]
fn unchanged_nested_install_is_synchronized_without_recovery_state() {
    let directory = Directory::new();
    let parent = directory.0.join("deployment");
    fs::create_dir(&parent).unwrap();
    let root = HostRoot::authorize(&directory.0).unwrap();
    let generation = generation();
    let destinations = [("result".into(), "nested/result.json".into())];
    let limits = Limits::bounded();
    let installed = root
        .install(&generation, &destinations, "deployment/out", &limits)
        .unwrap();
    assert_eq!(
        installed.outcome,
        InstallOutcome::New,
        "{:?}",
        installed.error
    );
    let cleaned = root
        .recover("deployment/out", RecoveryAction::Cleanup, &limits)
        .unwrap();
    assert!(
        cleaned.synchronized && cleaned.recovery.is_none(),
        "{:?}",
        cleaned.error
    );

    let unchanged = root
        .install(&generation, &destinations, "deployment/out", &limits)
        .unwrap();
    assert_eq!(unchanged.outcome, InstallOutcome::Unchanged);
    assert!(unchanged.synchronized && !unchanged.cleanup_pending && unchanged.recovery.is_none());
    for name in [
        ".regen-stage-out",
        ".regen-old-out",
        ".regen-recovery-out.json",
    ] {
        assert!(
            !parent.join(name).exists(),
            "unexpected retained state: {name}"
        );
    }
}
#[test]
fn precommit_failure_preserves_previous_output() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("out")).unwrap();
    fs::write(directory.0.join("out/old.txt"), b"old complete generation").unwrap();
    let root = HostRoot::authorize(&directory.0).unwrap();
    let generation = generation();
    let destinations = vec![("result".into(), "new.json".into())];
    let observed = root
        .install_with(
            &generation,
            &destinations,
            "out",
            &Limits::bounded(),
            &Fail(InstallPoint::AfterStageSync),
        )
        .unwrap();
    assert_eq!(observed.outcome, InstallOutcome::Old);
    assert_eq!(
        fs::read(directory.0.join("out/old.txt")).unwrap(),
        b"old complete generation"
    );
    assert_eq!(
        root.recover("out", RecoveryAction::RestoreOld, &Limits::bounded())
            .unwrap()
            .outcome,
        InstallOutcome::Old
    );
    root.recover("out", RecoveryAction::Cleanup, &Limits::bounded())
        .unwrap();
    assert!(!directory.0.join(".regen-recovery-out.json").exists());
}
#[test]
fn interruption_after_old_rename_can_finish_or_restore_explicitly() {
    for action in [RecoveryAction::FinishNew, RecoveryAction::RestoreOld] {
        let directory = Directory::new();
        fs::create_dir(directory.0.join("out")).unwrap();
        fs::write(directory.0.join("out/old.txt"), b"old").unwrap();
        let root = HostRoot::authorize(&directory.0).unwrap();
        let observed = root
            .install_with(
                &generation(),
                &[("result".into(), "new.json".into())],
                "out",
                &Limits::bounded(),
                &Fail(InstallPoint::AfterOldRename),
            )
            .unwrap();
        assert_eq!(observed.outcome, InstallOutcome::Uncertain);
        assert!(!directory.0.join("out").exists());
        let recovered = root.recover("out", action, &Limits::bounded()).unwrap();
        assert_eq!(
            recovered.outcome,
            if action == RecoveryAction::FinishNew {
                InstallOutcome::New
            } else {
                InstallOutcome::Old
            }
        );
        assert!(recovered.synchronized);
    }
}
#[test]
fn sync_readback_cleanup_failure_never_claims_installed_success() {
    for point in [
        InstallPoint::AfterNewRename,
        InstallPoint::BeforeParentSync,
        InstallPoint::BeforeReadback,
        InstallPoint::BeforeCleanup,
    ] {
        let directory = Directory::new();
        let root = HostRoot::authorize(&directory.0).unwrap();
        let observation = root
            .install_with(
                &generation(),
                &[("result".into(), "new.json".into())],
                "out",
                &Limits::bounded(),
                &Fail(point),
            )
            .unwrap();
        assert_eq!(observation.outcome, InstallOutcome::Uncertain);
        assert!(!observation.synchronized);
        let recovered = root
            .recover("out", RecoveryAction::FinishNew, &Limits::bounded())
            .unwrap();
        assert_eq!(recovered.outcome, InstallOutcome::New);
        assert!(recovered.synchronized);
    }
}
#[cfg(unix)]
#[test]
fn host_rejects_symlinks_even_inside_authorized_root() {
    let directory = Directory::new();
    fs::write(directory.0.join("data"), b"false").unwrap();
    std::os::unix::fs::symlink("data", directory.0.join("link")).unwrap();
    let root = HostRoot::authorize(&directory.0).unwrap();
    assert!(root.capture("link", 1024).is_err());
    std::os::unix::fs::symlink("data", directory.0.join("out")).unwrap();
    assert!(
        root.install(
            &generation(),
            &[("result".into(), "new.json".into())],
            "out",
            &Limits::bounded()
        )
        .is_err()
    );
}

#[cfg(windows)]
#[test]
fn host_rejects_junctions_even_inside_authorized_root() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("inside")).unwrap();
    fs::write(directory.0.join("inside/data"), b"false").unwrap();
    assert!(
        std::process::Command::new("cmd")
            .current_dir(&directory.0)
            .args(["/D", "/C", "mklink", "/J", "link", "inside"])
            .status()
            .unwrap()
            .success()
    );
    let root = HostRoot::authorize(&directory.0).unwrap();
    assert_eq!(root.capture("link/data", 1024).unwrap_err().code, "symlink");
}

#[test]
fn convenience_output_binding_is_actual_declared_resource_not_side_configuration() {
    let limits = Limits::bounded();
    let input = Document::parse(b"false", &limits).unwrap();
    let config = Document::parse(
        br#"{"format":"regen.select-config/1","paths":[[]],"missing":"reject"}"#,
        &limits,
    )
    .unwrap();
    let declaration_bytes =
        serde_json::to_vec(&declaration("chosen", "application/json", 1024)).unwrap();
    let document = Document::parse(&declaration_bytes, &limits).unwrap();
    let first = regen_build::baseline::transform_json(
        BuildNodeKind::Select,
        &[("input", &input)],
        &config,
        &document,
        "request",
        &native_identity(),
        &limits,
    )
    .unwrap();
    let changed_bytes =
        serde_json::to_vec_pretty(&declaration("chosen", "application/json", 1024)).unwrap();
    let changed = Document::parse(&changed_bytes, &limits).unwrap();
    let second = regen_build::baseline::transform_json(
        BuildNodeKind::Select,
        &[("input", &input)],
        &config,
        &changed,
        "request",
        &native_identity(),
        &limits,
    )
    .unwrap();
    assert_eq!(
        first
            .generation
            .get("chosen")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"[false]"
    );
    assert_eq!(
        first.generation.inventory_json().unwrap(),
        second.generation.inventory_json().unwrap()
    );
    let before = first
        .closure
        .with_resources(|r| r.closure_sha256.0.to_owned());
    let after = second
        .closure
        .with_resources(|r| r.closure_sha256.0.to_owned());
    assert_ne!(before, after);
    assert_eq!(first.closure.source.digest(), input.digest());
    assert_eq!(first.closure.configuration.digest(), config.digest());
    let conflicting_bytes =
        serde_json::to_vec(&declaration("input", "application/json", 1024)).unwrap();
    let conflicting = Document::parse(&conflicting_bytes, &limits).unwrap();
    assert!(
        regen_build::baseline::transform_json(
            BuildNodeKind::Select,
            &[("input", &input)],
            &config,
            &conflicting,
            "request",
            &native_identity(),
            &limits
        )
        .is_err()
    );
}

#[test]
fn incomplete_install_destinations_preserve_the_old_generation() {
    for destinations in [vec![], vec![("first".into(), "first.json".into())]] {
        let directory = Directory::new();
        fs::create_dir(directory.0.join("out")).unwrap();
        fs::write(
            directory.0.join("out/sentinel"),
            b"previous complete output",
        )
        .unwrap();
        let declarations = [
            declaration("first", "application/json", 32),
            declaration("second", "application/json", 32),
        ];
        let mut sink = StagingSink::new(&declarations, &Limits::bounded()).unwrap();
        for (d, bytes) in declarations
            .iter()
            .zip([b"false".as_slice(), b"null".as_slice()])
        {
            let stream = d.with_view(|d| sink.begin(d)).unwrap();
            sink.write(stream, bytes).unwrap();
            sink.end(stream).unwrap();
        }
        let generation = sink.finish("complete-install").unwrap();
        let root = HostRoot::authorize(&directory.0).unwrap();
        let result = root.install(&generation, &destinations, "out", &Limits::bounded());
        assert!(
            result.is_err(),
            "missing output destinations were installed"
        );
        assert_eq!(
            fs::read(directory.0.join("out/sentinel")).unwrap(),
            b"previous complete output"
        );
    }
}

#[test]
fn recovery_preserves_shorter_user_replacements_in_staging() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("out")).unwrap();
    fs::write(directory.0.join("out/old.txt"), b"old").unwrap();
    let root = HostRoot::authorize(&directory.0).unwrap();
    root.install_with(
        &generation(),
        &[("result".into(), "new.json".into())],
        "out",
        &Limits::bounded(),
        &Fail(InstallPoint::AfterStageSync),
    )
    .unwrap();
    let changed = directory.0.join(".regen-stage-out/new.json");
    fs::write(&changed, b"x").unwrap();
    let result = root.recover("out", RecoveryAction::Cleanup, &Limits::bounded());
    assert_eq!(
        fs::read(&changed).unwrap(),
        b"x",
        "cleanup deleted divergent user bytes"
    );
    if let Ok(observation) = result {
        assert!(observation.cleanup_pending || !observation.synchronized);
    }
    assert_eq!(fs::read(directory.0.join("out/old.txt")).unwrap(), b"old");
}

#[test]
fn recovery_preserves_unaccounted_empty_directories() {
    for (point, retained) in [
        (InstallPoint::AfterStageSync, ".regen-stage-out"),
        (InstallPoint::BeforeCleanup, ".regen-old-out"),
    ] {
        let directory = Directory::new();
        fs::create_dir(directory.0.join("out")).unwrap();
        fs::write(directory.0.join("out/old.txt"), b"old").unwrap();
        let root = HostRoot::authorize(&directory.0).unwrap();
        root.install_with(
            &generation(),
            &[("result".into(), "new.json".into())],
            "out",
            &Limits::bounded(),
            &Fail(point),
        )
        .unwrap();
        let added = directory.0.join(retained).join("user-created-empty");
        fs::create_dir(&added).unwrap();
        let result = root.recover("out", RecoveryAction::Cleanup, &Limits::bounded());
        assert!(added.is_dir(), "cleanup deleted a user-created directory");
        if let Ok(observation) = result {
            assert!(observation.cleanup_pending || !observation.synchronized);
        }
    }
}

#[test]
fn opaque_output_enforces_its_per_stream_byte_bound() {
    let mut limits = Limits::bounded();
    limits.stream_bytes = 1;
    let declarations = [declaration("text", "text/plain", 2)];
    let mut sink = match StagingSink::new(&declarations, &limits) {
        Ok(sink) => sink,
        Err(error) => {
            assert_eq!(
                error.disposition,
                regen_core::contracts::Disposition::LimitExceeded
            );
            return;
        }
    };
    let stream = declarations[0].with_view(|d| sink.begin(d)).unwrap();
    assert!(matches!(
        sink.write(stream, b"ab"),
        Err(regen_core::SinkError::LimitExceeded)
    ));
    assert!(sink.finish("bounded-stream").is_err());
}

#[test]
fn sequential_outputs_enforce_the_total_stream_count() {
    let mut limits = Limits::bounded();
    limits.streams = 1;
    let declarations = [
        declaration("first", "text/plain", 1),
        declaration("second", "text/plain", 1),
    ];
    let mut sink = match StagingSink::new(&declarations, &limits) {
        Ok(sink) => sink,
        Err(error) => {
            assert_eq!(
                error.disposition,
                regen_core::contracts::Disposition::LimitExceeded
            );
            return;
        }
    };
    let stream = declarations[0].with_view(|d| sink.begin(d)).unwrap();
    sink.write(stream, b"a").unwrap();
    sink.end(stream).unwrap();
    assert!(matches!(
        declarations[1].with_view(|d| sink.begin(d)),
        Err(regen_core::SinkError::LimitExceeded)
    ));
    assert!(sink.finish("bounded-stream-count").is_err());
}

#[test]
fn lossy_text_extraction_does_not_assert_a_source_carrying_codec() {
    let limits = Limits::bounded();
    let input = Document::parse(
        br#"{"text":"kept","unselected":"not reconstructed"}"#,
        &limits,
    )
    .unwrap();
    let selection = Document::parse(br#"[{"kind":"key","key":"text"}]"#, &limits).unwrap();
    let bytes = serde_json::to_vec(&declaration("text", "text/plain", 1024)).unwrap();
    let declared = Document::parse(&bytes, &limits).unwrap();
    let result = extract_text(
        &input,
        &selection,
        &declared,
        "lossy-extraction",
        &native_identity(),
        &limits,
    )
    .unwrap();
    assert_eq!(
        result
            .generation
            .get("text")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"kept"
    );
    let inventory: serde_json::Value =
        serde_json::from_slice(&result.generation.inventory_json().unwrap()).unwrap();
    assert_eq!(inventory["source_carrying_codec"], false);
    result
        .generation
        .with_inventory(|inventory| assert!(!inventory.source_carrying_codec.0));
}

#[test]
fn baseline_collection_keeps_equal_named_inputs_as_distinct_occurrences() {
    let limits = Limits::bounded();
    let input = Document::parse(b"[false,null]", &limits).unwrap();
    let config = Document::parse(br#"{"format":"regen.collect-config/1","input_roles":["input"],"order":"invocation_input_order","flatten":"one_sequence_level","missing":"reject"}"#, &limits).unwrap();
    let raw = serde_json::to_vec(&declaration("result", "application/json", 1024)).unwrap();
    let declared = Document::parse(&raw, &limits).unwrap();
    let result = regen_build::baseline::transform_json(
        BuildNodeKind::Collect,
        &[("left", &input), ("right", &input)],
        &config,
        &declared,
        "named-collection",
        &native_identity(),
        &limits,
    )
    .unwrap();
    assert_eq!(
        result
            .generation
            .get("result")
            .unwrap()
            .read_bytes(1024, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"[false,null,false,null]"
    );
    assert_eq!(result.selection.sources, ["left", "right"]);
    assert_ne!(
        result.selection.selected_occurrences[0].source,
        result.selection.selected_occurrences[3].source
    );
}

#[test]
fn baseline_resolution_binds_only_explicit_named_resources() {
    let limits = Limits::bounded();
    let catalog = Document::parse(br#"{"value":false}"#, &limits).unwrap();
    let other = Document::parse(br#"{"value":null}"#, &limits).unwrap();
    let config = Document::parse(br#"{"format":"regen.resolve-config/1","references":[{"reference_id":"flag","artifact_id":"catalog","path":[{"kind":"key","key":"value"}]},{"reference_id":"empty","artifact_id":"other","path":[{"kind":"key","key":"value"}]}],"missing":"reject","cycles":"reject"}"#, &limits).unwrap();
    let raw = serde_json::to_vec(&declaration("result", "application/json", 1024)).unwrap();
    let declared = Document::parse(&raw, &limits).unwrap();
    let result = regen_build::baseline::transform_json(
        BuildNodeKind::Resolve,
        &[("catalog", &catalog), ("other", &other)],
        &config,
        &declared,
        "named-resolution",
        &native_identity(),
        &limits,
    )
    .unwrap();
    assert_eq!(
        result
            .generation
            .get("result")
            .unwrap()
            .read_bytes(1024, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        br#"{"flag":false,"empty":null}"#
    );
    let failure = regen_build::baseline::transform_json(
        BuildNodeKind::Resolve,
        &[("catalog", &catalog)],
        &config,
        &declared,
        "missing-resolution",
        &native_identity(),
        &limits,
    )
    .err()
    .unwrap();
    assert_eq!(
        failure.error.disposition,
        regen_core::contracts::Disposition::DependencyIncomplete
    );
    let duplicate = regen_build::baseline::transform_json(
        BuildNodeKind::Resolve,
        &[("catalog", &catalog), ("catalog", &other)],
        &config,
        &declared,
        "ambiguous-resolution",
        &native_identity(),
        &limits,
    )
    .err()
    .unwrap();
    assert_eq!(duplicate.error.code, "baseline_inputs");
}
