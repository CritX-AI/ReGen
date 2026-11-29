// SPDX-License-Identifier: Apache-2.0
use super::*;
#[test]
fn native_guide_retains_last_good_and_rebinds_real_originals() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let directory = Directory(
        std::env::temp_dir().join(format!("regen-native-guide-{}-{nonce}", std::process::id())),
    );
    fs::create_dir(&directory.0).unwrap();
    let source = directory.0.join("originals");
    let inputs = directory.0.join("controls");
    let output = directory.0.join("development");
    for path in [&source, &inputs, &output] {
        fs::create_dir(path).unwrap();
    }
    fs::create_dir(output.join("generations")).unwrap();
    fs::write(
        source.join("README.md"),
        "# First original\n\nNative document.\n",
    )
    .unwrap();
    fs::write(
        inputs.join("pages.json"),
        encode(&json!([{"source":"README.md","title":"Guide","slug":"","id":"home"}])).unwrap(),
    )
    .unwrap();
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let mut builder = GuideBuilder::new(
        &source,
        Some(&inputs),
        Some(renderer),
        None,
        "guide-test",
        &output,
    )
    .unwrap();
    let session =
        service::Session::development("guide-test", service::Limits::documentation()).unwrap();
    let cancel = regen_dev::watch::Cancel::default();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    let first = session.status().unwrap().generation.unwrap();
    let html = session
        .respond("GET", &format!("/g/{first}/guide/index.html"))
        .unwrap();
    assert!(
        std::str::from_utf8(&html.body)
            .unwrap()
            .contains("First original")
    );
    assert_eq!(
        &*session
            .respond(
                "GET",
                &format!("/g/{first}/guide/assets/source/README.md.txt")
            )
            .unwrap()
            .body,
        b"# First original\n\nNative document.\n"
    );
    let catalog: Value =
        serde_json::from_slice(&fs::read(output.join("editor-session.json")).unwrap()).unwrap();
    assert!(
        catalog["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["path"] == "README.md")
    );
    assert!(
        !catalog["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["path"].as_str().unwrap().contains("native-inputs"))
    );
    fs::write(source.join("README.md"), [0xff, 0xfe]).unwrap();
    assert!(!session.rebuild(&mut builder, &output, &cancel).unwrap());
    assert_eq!(session.status().unwrap().latest_attempt, "failed");
    assert_eq!(
        session.status().unwrap().generation.as_deref(),
        Some(first.as_str())
    );
    assert_eq!(
        session
            .respond("GET", &format!("/g/{first}/guide/index.html"))
            .unwrap()
            .body,
        html.body
    );
    fs::write(source.join("README.md"), "# Repaired original\n").unwrap();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    let next = session.status().unwrap().generation.unwrap();
    assert_ne!(next, first);
    let catalog: Value =
        serde_json::from_slice(&fs::read(output.join("editor-session.json")).unwrap()).unwrap();
    assert_eq!(catalog["generation"], next);
    assert!(
        std::str::from_utf8(
            &session
                .respond("GET", &format!("/g/{next}/guide/index.html"))
                .unwrap()
                .body
        )
        .unwrap()
        .contains("Repaired original")
    );
    assert_eq!(
        session
            .respond("GET", "/editor-session.json")
            .unwrap()
            .status,
        404
    );
}

#[test]
fn live_guide_serves_retained_showcase_downloads()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let directory = tempfile_directory(nonce);
    let output = directory.0.join("output");
    let inputs = directory.0.join("inputs");
    fs::create_dir(&inputs)?;
    fs::create_dir_all(output.join("generations"))?;
    fs::write(
        inputs.join("pages.json"),
        encode(&json!([
            {"source":"docs/formats.md","slug":"","title":"Formats","id":"formats"},
            {"source":"docs/report-mapping.md","slug":"reports","title":"Reports","id":"reports"}
        ]))?,
    )?;
    let mut builder = GuideBuilder::new(&source, Some(&inputs), None, None, "downloads", &output)?;
    let session = service::Session::development("downloads", service::Limits::documentation())?;
    assert!(
        session.rebuild(&mut builder, &output, &NeverCancel)?,
        "{}",
        session.status()?.diagnostic
    );
    let generation = session.status()?.generation.ok_or("missing generation")?;
    for (route, original, media) in [
        (
            "csv-round-trip/input",
            "transformations/showcases/csv/test-records.csv",
            "text/csv",
        ),
        (
            "csv-round-trip/output-1",
            "transformations/showcases/csv/test-records.jsonl",
            "application/x-ndjson",
        ),
        (
            "csv-round-trip/element-trace",
            "transformations/showcases/csv/showcase-trace.json",
            "application/json",
        ),
        (
            "markdown-round-trip/output-1",
            "transformations/showcases/html/article.html",
            "text/plain",
        ),
        (
            "mapped-findings/report",
            "report-mapping/diagnostics.jsonl",
            "application/jsonl",
        ),
    ] {
        let response = session.respond(
            "GET",
            &format!("/g/{generation}/guide/assets/showcase/{route}.txt"),
        )?;
        assert_eq!(response.status, 200, "{route}");
        assert_eq!(response.media_type, media);
        assert_eq!(
            &*response.body,
            fs::read(source.join("examples").join(original))?
        );
    }
    Ok(())
}

#[test]
fn derived_discovery_keeps_added_and_removed_documents_in_the_generation() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = tempfile_directory(nonce);
    let source = directory.0.join("source");
    let output = directory.0.join("output");
    fs::create_dir_all(source.join("docs")).unwrap();
    fs::create_dir(source.join("extra")).unwrap();
    fs::create_dir_all(output.join("generations")).unwrap();
    fs::write(source.join("README.md"), "# Original guide\n").unwrap();
    fs::write(
        source.join("docs/guide-pages.json"),
        encode(&json!({"format":"regen.guide-selection/1",
        "pages":[{"source":"README.md","title":"Guide","slug":"","id":"home"}],
        "supplementary_roots":["extra"],"excluded_components":[]}))
        .unwrap(),
    )
    .unwrap();
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let mut builder =
        GuideBuilder::new(&source, None, Some(renderer), None, "topology", &output).unwrap();
    let session =
        service::Session::development("topology", service::Limits::documentation()).unwrap();
    let cancel = regen_dev::watch::Cancel::default();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    fs::write(source.join("extra/added.md"), "# Newly selected original\n").unwrap();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    let added = session.status().unwrap().generation.unwrap();
    assert!(
        std::str::from_utf8(
            &session
                .respond(
                    "GET",
                    &format!("/g/{added}/guide/source-extra-added/index.html")
                )
                .unwrap()
                .body
        )
        .unwrap()
        .contains("Newly selected original")
    );
    fs::remove_file(source.join("extra/added.md")).unwrap();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    let removed = session.status().unwrap().generation.unwrap();
    assert_eq!(
        session
            .respond(
                "GET",
                &format!("/g/{removed}/guide/source-extra-added/index.html")
            )
            .unwrap()
            .status,
        404
    );
    let catalog: Value =
        serde_json::from_slice(&fs::read(output.join("editor-session.json")).unwrap()).unwrap();
    assert!(
        !catalog["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|source| source["path"] == "extra/added.md")
    );
}
struct TemporaryDirectory(PathBuf);
impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn tempfile_directory(nonce: u128) -> TemporaryDirectory {
    let path = std::env::temp_dir().join(format!(
        "regen-derived-guide-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&path).unwrap();
    TemporaryDirectory(path)
}

#[test]
fn discovery_refuses_unregistered_roots_before_authorizing_them() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = tempfile_directory(nonce);
    let allowed = directory.0.join("allowed");
    let foreign = directory.0.join("foreign");
    fs::create_dir(&allowed).unwrap();
    fs::create_dir(&foreign).unwrap();
    let inputs = Inputs::discovery();
    let root = InputRoot::authorize(&allowed, &inputs).unwrap();
    let frozen = BTreeSet::from([root.id().to_owned()]);
    inputs.freeze(&frozen).unwrap();
    let error = InputRoot::authorize(&foreign, &inputs).err().unwrap();
    assert_eq!(error.code, "docs_roots");
    assert_eq!(
        inputs.paths().unwrap().into_values().collect::<Vec<_>>(),
        vec![allowed.canonicalize().unwrap()]
    );
    let snapshot = Inputs::snapshot(&[], &frozen);
    assert_eq!(
        InputRoot::authorize(&foreign, &snapshot)
            .err()
            .unwrap()
            .code,
        "docs_roots"
    );
}

#[cfg(unix)]
#[test]
fn supplementary_source_selection_does_not_follow_directory_symlinks() {
    supplementary_source_rejects_redirect(|source, foreign| {
        std::os::unix::fs::symlink(foreign, source.join("extra")).unwrap();
    });
}

#[cfg(windows)]
#[test]
fn supplementary_source_selection_does_not_follow_directory_junctions() {
    supplementary_source_rejects_redirect(|source, _foreign| {
        assert!(
            std::process::Command::new("cmd")
                .current_dir(source)
                .args(["/D", "/C", "mklink", "/J", "extra", r"..\foreign"])
                .status()
                .unwrap()
                .success()
        );
    });
}

#[cfg(any(unix, windows))]
fn supplementary_source_rejects_redirect(
    make_link: impl FnOnce(&std::path::Path, &std::path::Path),
) {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = tempfile_directory(nonce);
    let source = directory.0.join("source");
    let foreign = directory.0.join("foreign");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&foreign).unwrap();
    fs::write(
        foreign.join("private.md"),
        "# Outside selected source authority\n",
    )
    .unwrap();
    make_link(&source, &foreign);
    assert_eq!(
        markdown_files(&source, &["extra".into()], &[])
            .unwrap_err()
            .code,
        "docs_selection"
    );
}

#[test]
fn declared_generated_destination_roots_cannot_expand_after_launch() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = tempfile_directory(nonce);
    let subject = directory.0.join("subject");
    let companion = directory.0.join("companion");
    let foreign = directory.0.join("foreign");
    for root in [&subject, &companion, &foreign] {
        fs::create_dir(root).unwrap();
    }
    let inputs = Inputs::discovery();
    let mut routing = SourceRouting {
        format: "regen.documentation-source-routing/1".into(),
        current_root: "subject".into(),
        roots: BTreeMap::from([
            ("subject".into(), subject.clone()),
            ("companion".into(), companion.clone()),
        ]),
        guide_prefix: "guide".into(),
        pages: vec![SourceRoute {
            root: "companion".into(),
            source: "target.md".into(),
            destination: "references/target/index.html".into(),
        }],
    };
    let current = subject.canonicalize().unwrap();
    routing.validate(&current, &inputs).unwrap();
    assert_eq!(
        routing
            .locate(&current, "docs/home.md", "../../companion/nested/target.md")
            .unwrap(),
        Some(("companion", "nested/target.md".into()))
    );
    assert!(
        routing
            .locate(
                &current,
                "docs/home.md",
                &"../".repeat(current.components().count() + 1),
            )
            .is_err()
    );
    assert!(
        routing
            .locate(&current, "README.md", "C:private.md")
            .is_err()
    );
    let frozen = inputs.sources().unwrap().roots.keys().cloned().collect();
    inputs.freeze(&frozen).unwrap();
    let foreign = foreign.canonicalize().unwrap();
    routing.roots.insert("companion".into(), foreign.clone());
    assert_eq!(
        routing.validate(&current, &inputs).unwrap_err().code,
        "docs_roots"
    );
    assert!(
        !inputs
            .paths()
            .unwrap()
            .values()
            .any(|path| path == &foreign)
    );
}

#[test]
fn removing_the_last_companion_attachment_keeps_frozen_editor_roots() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = tempfile_directory(nonce);
    let source = directory.0.join("subject");
    let companion = directory.0.join("companion");
    let inputs = directory.0.join("controls");
    let output = directory.0.join("output");
    for root in [&source, &companion, &inputs, &output] {
        fs::create_dir(root).unwrap();
    }
    fs::create_dir(output.join("generations")).unwrap();
    fs::write(
        source.join("README.md"),
        "# Guide\n\n[Attachment](../companion/nested/note.txt)\n",
    )
    .unwrap();
    fs::create_dir(companion.join("nested")).unwrap();
    fs::write(
        companion.join("nested/note.txt"),
        "Actual companion attachment\n",
    )
    .unwrap();
    fs::write(
        inputs.join("pages.json"),
        encode(&json!([{"source":"README.md","title":"Guide","slug":"","id":"home"}])).unwrap(),
    )
    .unwrap();
    fs::write(
        inputs.join("routing.json"),
        encode(
            &json!({"format":"regen.documentation-source-routing/1","current_root":"subject",
        "roots":{"subject":source,"companion":companion},"guide_prefix":"guide",
        "pages":[{"root":"subject","source":"README.md","destination":"guide/index.html"}]}),
        )
        .unwrap(),
    )
    .unwrap();
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let mut builder = GuideBuilder::new(
        &source,
        Some(&inputs),
        Some(renderer),
        Some("routing.json"),
        "companion-roots",
        &output,
    )
    .unwrap();
    let session =
        service::Session::development("companion-roots", service::Limits::documentation()).unwrap();
    let cancel = regen_dev::watch::Cancel::default();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    let generation = session.status().unwrap().generation.unwrap();
    assert_eq!(
        &*session
            .respond(
                "GET",
                &format!("/g/{generation}/guide/assets/source/companion/nested/note.txt.txt"),
            )
            .unwrap()
            .body,
        b"Actual companion attachment\n"
    );
    let companion = companion.canonicalize().unwrap();
    let first: Value =
        serde_json::from_slice(&fs::read(output.join("editor-session.json")).unwrap()).unwrap();
    assert!(
        first["source_roots"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|root| root["path"].as_str())
            .any(|path| Path::new(path)
                .canonicalize()
                .is_ok_and(|path| path == companion))
    );
    fs::write(source.join("README.md"), "# Guide without the attachment\n").unwrap();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    let next: Value =
        serde_json::from_slice(&fs::read(output.join("editor-session.json")).unwrap()).unwrap();
    assert_eq!(next["source_roots"], first["source_roots"]);
    let generation = session.status().unwrap().generation.unwrap();
    assert!(
        std::str::from_utf8(
            &session
                .respond("GET", &format!("/g/{generation}/guide/index.html"))
                .unwrap()
                .body
        )
        .unwrap()
        .contains("Guide without the attachment")
    );
}
#[test]
fn development_session_builds_and_catalogs_under_one_selected_capacity_and_mode() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let build = |name: &str, selection: site::Generation| {
        let directory = Directory(std::env::temp_dir().join(format!(
            "regen-guide-selection-{name}-{}-{nonce}",
            std::process::id()
        )));
        fs::create_dir(&directory.0).unwrap();
        let source = directory.0.join("originals");
        let inputs = directory.0.join("controls");
        let output = directory.0.join("development");
        for path in [&source, &inputs, &output] {
            fs::create_dir(path).unwrap();
        }
        fs::create_dir(output.join("generations")).unwrap();
        fs::write(source.join("README.md"), "# Selected\n\nNative document.\n").unwrap();
        fs::write(
            inputs.join("pages.json"),
            encode(&json!([{"source":"README.md","title":"Guide","slug":"","id":"home"}])).unwrap(),
        )
        .unwrap();
        let mut builder = GuideBuilder::new(
            &source,
            Some(&inputs),
            Some(renderer),
            None,
            "guide-test",
            &output,
        )
        .unwrap()
        .select(selection);
        let session =
            service::Session::development("guide-test", service::Limits::documentation()).unwrap();
        let cancel = regen_dev::watch::Cancel::default();
        let built = session.rebuild(&mut builder, &output, &cancel).unwrap();
        (directory, output, session, built)
    };
    let get = |session: &service::Session, path: &str| {
        let generation = session.status().unwrap().generation.unwrap();
        session
            .respond("GET", &format!("/g/{generation}/{path}"))
            .unwrap()
    };
    // Defaults: the large capacity documentation always ran under, a complete
    // build and no tailored statement.
    let (_full_directory, full_output, full, built) =
        build("full", generation(None, None).unwrap());
    assert!(built);
    let index: Value = serde_json::from_slice(&get(&full, "guide/regen-site.json").body).unwrap();
    assert_eq!(
        index["generation"]["capacity"],
        "regen.site-capacity.large/1"
    );
    assert_eq!(
        index["generation"]["limits"],
        serde_json::to_value(Limits::native_documentation()).unwrap()
    );
    assert_eq!(index["generation"]["mode"], "full");
    assert_eq!(get(&full, "guide/regen-tailored-build.txt").status, 404);
    let complete = get(&full, "guide/index.html").body;
    let adapter: Value = serde_json::from_slice(&get(&full, "adapter.json").body).unwrap();
    assert_eq!(adapter["generation"]["mode"], "full");
    assert_eq!(
        adapter["generation"]["capacity"],
        "regen.site-capacity.large/1"
    );
    assert_eq!(adapter["generation"]["limits"]["report_bytes"], 67_108_864);
    assert_eq!(
        adapter["generation"]["limits"]["memory_bytes"],
        1_073_741_824
    );
    assert!(full_output.join("editor-session.json").exists());
    let reports = index["page_reports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["report"]["artifact"]["bytes"].as_u64().unwrap())
        .sum::<u64>();

    // The bounded capacity stays selectable: one selection for the build and
    // its catalog, recorded as the capacity actually used.
    let (_bounded_directory, bounded_output, bounded, built) =
        build("bounded", generation(Some("bounded"), None).unwrap());
    assert!(built);
    let index: Value =
        serde_json::from_slice(&get(&bounded, "guide/regen-site.json").body).unwrap();
    assert_eq!(
        index["generation"]["capacity"],
        "regen.site-capacity.bounded/1"
    );
    assert_eq!(index["generation"]["limits"]["report_bytes"], 16_777_216);
    assert!(bounded_output.join("editor-session.json").exists());
    let (_named_directory, _named_output, named, built) =
        build("large", generation(Some("large"), None).unwrap());
    assert!(built);
    let index: Value = serde_json::from_slice(&get(&named, "guide/regen-site.json").body).unwrap();
    assert_eq!(
        index["generation"]["capacity"],
        "regen.site-capacity.large/1"
    );

    // A live development session admits a dev build and says what it is.
    let (_dev_directory, dev_output, dev, built) =
        build("dev", generation(None, Some("dev")).unwrap());
    assert!(built);
    let index: Value = serde_json::from_slice(&get(&dev, "guide/regen-site.json").body).unwrap();
    assert_eq!(index["generation"]["mode"], "dev");
    assert_eq!(
        index["generation"]["omitted"],
        json!(["page_reports.page.rendering.observations"])
    );
    let notice = get(&dev, "guide/regen-tailored-build.txt");
    assert_eq!(notice.status, 200);
    assert!(notice.body.starts_with(b"ReGen tailored build: mode dev\n"));
    let page = String::from_utf8(get(&dev, "guide/index.html").body.to_vec()).unwrap();
    let complete = String::from_utf8(complete.to_vec()).unwrap();
    let statement = String::from_utf8(site::tailored_banner(site::GenerationMode::Dev)).unwrap();
    let before_binding = |page: &str| -> String {
        page.rsplit_once("<!--regen-source-binding/1 ")
            .unwrap()
            .0
            .to_owned()
    };
    // The same page with one visible statement as the last body element.
    assert_eq!(page.matches(&statement).count(), 1);
    assert!(page.contains(&format!("{statement}</body>")));
    assert!(page.ends_with("regen-site.json--><!--regen-tailored-build/1 dev-->"));
    assert_eq!(
        before_binding(&page).replacen(&statement, "", 1),
        before_binding(&complete)
    );
    let adapter: Value = serde_json::from_slice(&get(&dev, "adapter.json").body).unwrap();
    assert_eq!(adapter["generation"]["mode"], "dev");
    let catalog: Value =
        serde_json::from_slice(&fs::read(dev_output.join("editor-session.json")).unwrap()).unwrap();
    assert_eq!(catalog["live"], true);
    let entry = &index["page_reports"][0]["report"];
    let body = regen_render::site::page_report::decode(
        &get(
            &dev,
            &format!("guide/{}", entry["destination"].as_str().unwrap()),
        )
        .body,
        &Limits::bounded(),
    )
    .unwrap();
    assert!(body["page"]["rendering"]["observations"].is_null());
    assert!(!body["page"]["elements"].as_array().unwrap().is_empty());
    assert!(entry["artifact"]["bytes"].as_u64().unwrap() < reports);

    // A selection whose report ceiling the complete build exceeds is refused
    // as a failed attempt; nothing is published and no catalog is written.
    let mut limits = Limits::bounded();
    limits.report_bytes = reports / 2;
    let (_small_directory, small_output, small, built) = build(
        "small",
        site::Generation {
            limits,
            mode: site::GenerationMode::Full,
        },
    );
    assert!(!built);
    assert_eq!(small.status().unwrap().latest_attempt, "failed");
    assert!(small.status().unwrap().generation.is_none());
    assert!(!small_output.join("editor-session.json").exists());
    // The docs-dev command refuses a mode that has no page reports to bind.
    let arguments = BTreeMap::from([
        (
            "source-root".to_owned(),
            renderer.to_str().unwrap().to_owned(),
        ),
        (
            "output".to_owned(),
            small_output.to_str().unwrap().to_owned(),
        ),
        ("session".to_owned(), "guide-test".to_owned()),
        ("mode".to_owned(), "quick".to_owned()),
    ]);
    assert_eq!(run(&arguments).unwrap_err().code, "usage");
    for (name, value) in [("mode", "fast"), ("capacity", "huge")] {
        let mut unknown = arguments.clone();
        unknown.remove("mode");
        unknown.insert(name.to_owned(), value.to_owned());
        assert!(run(&unknown).is_err(), "{name}");
    }
}

#[test]
fn a_derived_selection_names_its_glossary_and_a_glossary_edit_rebuilds_the_guide() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = tempfile_directory(nonce);
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let source = directory.0.join("source");
    let output = directory.0.join("output");
    fs::create_dir_all(source.join("docs/case")).unwrap();
    fs::create_dir_all(output.join("generations")).unwrap();
    for path in [
        "docs/guide-pages.json",
        "docs/glossary.json",
        "docs/glossary.md",
        "docs/index.md",
        "docs/case/argument.md",
    ] {
        fs::copy(
            renderer.join("examples/glossary").join(path),
            source.join(path),
        )
        .unwrap();
    }
    let mut builder =
        GuideBuilder::new(&source, None, Some(renderer), None, "glossary", &output).unwrap();
    let session =
        service::Session::development("glossary", service::Limits::documentation()).unwrap();
    let cancel = regen_dev::watch::Cancel::default();
    let page = |session: &service::Session| {
        let generation = session.status().unwrap().generation.unwrap();
        String::from_utf8(
            session
                .respond("GET", &format!("/g/{generation}/guide/glossary/index.html"))
                .unwrap()
                .body
                .to_vec(),
        )
        .unwrap()
    };
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    assert!(page(&session).contains("One closed <span class=\"regen-term\" data-term=\"manifest\">manifest</span> and the files it names"));
    // The glossary is a watched source: an edit reaches the next generation.
    let glossary = fs::read_to_string(source.join("docs/glossary.json")).unwrap();
    fs::write(
        source.join("docs/glossary.json"),
        glossary.replace("handed over as a whole", "handed over in one piece"),
    )
    .unwrap();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    assert!(page(&session).contains("and the files it names, handed over in one piece."));
    // The selection names it; naming it on the command line as well refuses.
    let mut twice = GuideBuilder::new(
        &source,
        None,
        Some(renderer),
        None,
        "glossary-twice",
        &output,
    )
    .unwrap()
    .glossary(Some(GlossarySelection {
        source: "docs/glossary.json".into(),
        page: "p03-glossary".into(),
    }));
    let Err(error) = twice.sources() else {
        panic!("a glossary named twice was admitted")
    };
    assert!(
        error.message.contains("the glossary is named twice"),
        "{}",
        error.message
    );
}
#[test]
fn a_derived_selection_names_its_title_and_includes_and_an_include_edit_rebuilds_the_guide()
-> Result<()> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = tempfile_directory(nonce);
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let source = directory.0.join("source");
    let output = directory.0.join("output");
    fs::create_dir_all(source.join("docs")).unwrap();
    fs::create_dir_all(source.join("build")).unwrap();
    fs::create_dir_all(output.join("generations")).unwrap();
    fs::write(
        source.join("README.md"),
        "# Rules\n\n```regen-include\nrules\n```\n\n```regen-include\nrecords\n```\n",
    )
    .unwrap();
    fs::write(source.join("build/rules.md"), "Generated rule CX-1.\n").unwrap();
    fs::write(source.join("rules.toml"), "[[rules]]\nid = \"CX-2\"\n").unwrap();
    fs::write(
        source.join("rules.tera"),
        "{% for rule in data.rules %}Record {{ rule.id }}.{% endfor %}\n",
    )
    .unwrap();
    fs::write(
        source.join("docs/guide-pages.json"),
        encode(&json!({"format":"regen.guide-selection/1","title":"Development guidelines",
        "pages":[{"source":"README.md","title":"Rules","slug":"","id":"home","features":["custom-parser"]}],
        "supplementary_roots":[],"excluded_components":[],
        "includes":{"rules":{"source":"build/rules.md"},"records":{"template":"rules.tera","data":"rules.toml"}}}))?,
    )
    .map_err(io)?;
    let mut builder =
        GuideBuilder::new(&source, None, Some(renderer), None, "includes", &output).unwrap();
    let session =
        service::Session::development("includes", service::Limits::documentation()).unwrap();
    let cancel = regen_dev::watch::Cancel::default();
    let page = |session: &service::Session| {
        let generation = session.status().unwrap().generation.unwrap();
        String::from_utf8(
            session
                .respond("GET", &format!("/g/{generation}/guide/index.html"))
                .unwrap()
                .body
                .to_vec(),
        )
        .unwrap()
    };
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    let home = page(&session);
    assert!(
        home.contains("<p class=\"site-title\">Development guidelines</p>"),
        "{home}"
    );
    assert!(
        home.contains("<p>Generated rule CX-1.</p>") && home.contains("<p>Record CX-2.</p>"),
        "{home}"
    );
    // Included files are watched sources: an edit of the data reaches the next generation.
    fs::write(source.join("rules.toml"), "[[rules]]\nid = \"CX-3\"\n").unwrap();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    assert!(page(&session).contains("<p>Record CX-3.</p>"));
    Ok(())
}
