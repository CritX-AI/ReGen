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
    .unwrap()
    .select(
        generation(None, Records::Complete).unwrap(),
        Records::Complete,
    );
    let session =
        service::Session::development("guide-test", service::Limits::documentation()).unwrap();
    let cancel = regen_dev::watch::Cancel::default();
    assert!(session.rebuild(&mut builder, &output, &cancel).unwrap());
    let first = session.status().unwrap().generation.unwrap();
    // Source inspection keeps the records beside the generation, never served.
    for record in [
        "guide/regen-site.json",
        "adapter.json",
        "native-inputs/site.json",
    ] {
        assert_eq!(
            session
                .respond("GET", &format!("/g/{first}/{record}"))
                .unwrap()
                .status,
            404,
            "{record}"
        );
    }
    assert!(
        output
            .join(format!("generations/{first}/guide/regen-site.json"))
            .is_file()
    );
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
    let mut builder = GuideBuilder::new(&source, None, Some(renderer), None, "topology", &output)
        .unwrap()
        .select(
            generation(None, Records::Complete).unwrap(),
            Records::Complete,
        );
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    // Parallel test cases can observe the same system clock tick.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "regen-derived-guide-{}-{nonce}-{serial}",
        std::process::id()
    ));
    fs::create_dir(&path).unwrap();
    TemporaryDirectory(path)
}

fn copy_reference_shell(source: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .ok_or("renderer")?;
    let inputs = Inputs::discovery();
    reference_shell(
        &mut Closure {
            blobs: Vec::new(),
            total: 0,
        },
        &mut BTreeMap::new(),
        &InputRoot::authorize(renderer, &inputs)?,
        &Limits::bounded(),
        ReferenceShellOptions {
            glossary: true,
            font_base: None,
            regen_brand: true,
            has_skills: false,
        },
    )?;
    for path in inputs
        .sources()?
        .bindings
        .into_iter()
        .map(|b| b.path)
        .chain(
            [
                "examples/documentation/diagram-palette.json",
                "docs/guide-navigation.json",
                "crates/regen-render/src/terms/component.css",
                "crates/regen-render/src/terms/component.js",
            ]
            .map(str::to_owned),
        )
    {
        let target = source.join(&path);
        fs::create_dir_all(target.parent().ok_or("resource directory")?)?;
        fs::copy(renderer.join(path), target)?;
    }
    fs::copy(
        renderer.join("examples/glossary/docs/glossary.json"),
        source.join("glossary.json"),
    )?;
    Ok(())
}

// A small authored shell fixes the childNodes positions independently of
// changes to the guide's page chrome. All resources are private copies.
fn precision_shell(source: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
    copy_reference_shell(source)?;
    fs::write(
        source.join("libraries/regen-docs/templates/page.html"),
        concat!(
            r#"<!doctype html><html lang="en"><head><title>Guide</title></head><body>"#,
            r#"<main title="{{ page.title }}">{{ page.description }}"#,
            "{% if page.data.map_opening %}<section>{{ page.data.map_opening | safe }}</section>{% endif %}",
            r#"<article>{% if translation_id == "copy" %}{{ page.data.body | replace(from="before", to="after") | safe }}"#,
            "{% else %}{{ page.data.body | safe }}{% endif %}</article></main></body></html>"
        ),
    )?;
    Ok(())
}

#[test]
fn live_map_keeps_article_origins_separate_from_stations_and_sidebar()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile_directory(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos(),
    );
    let [source, inputs, output] =
        ["originals", "selection", "private"].map(|p| directory.0.join(p));
    fs::create_dir(&inputs)?;
    fs::create_dir_all(output.join("generations"))?;
    copy_reference_shell(&source)?;
    fs::create_dir_all(source.join("docs"))?;
    let map = concat!(
        "# Choose a task on the map\r\n\r\nStart 𝛂 [here](../README.md).\r\n\r\n",
        "## Guide stations\r\n\r\n- [Home](../README.md)\r\n- [File](absent.bin)\r\n\r\n",
        "```text\r\n## Guide stations\r\n```\r\n\r\n",
        "## Before you start\r\n\r\nRead [this](../README.md).\r\n\r\n",
        "## For coding agents and integrators\r\n\r\n- [Agents](agents.md)\r\n"
    );
    fs::write(source.join("docs/map.md"), map)?;
    fs::write(source.join("docs/agents.md"), "# Agents\n")?;
    fs::write(
        source.join("README.md"),
        concat!(
            "# Home\n\n## Read the guide in order\n\n| Stage | Page | Outcome |\n",
            "| --- | --- | --- |\n| Transform | [Home](README.md) | Start |\n",
            "| | [Map](docs/map.md) | Choose |\n"
        ),
    )?;
    fs::write(
        inputs.join("pages.json"),
        encode(&json!([
            {"source":"README.md","title":"Home","slug":"","id":"home"},
            {"source":"docs/map.md","title":"Map","slug":"map","id":"map"},
            {"source":"docs/agents.md","title":"Agents","slug":"agent","id":"agent"}
        ]))?,
    )?;
    // The warning prepends generated bytes; the home page is processed last.
    fs::write(
        inputs.join(SETTINGS),
        encode(&json!({"format":SETTINGS_FORMAT,"missing_links":"placeholder"}))?,
    )?;
    let mut builder = GuideBuilder::new(&source, Some(&inputs), None, None, "map", &output)?
        .select(generation(None, Records::Complete)?, Records::Complete);
    let session = service::Session::development("map", service::Limits::documentation())?
        .with_diagnostics(|error| eprintln!("{error:?}"));
    let cancel = regen_dev::watch::Cancel::default();
    assert!(session.rebuild(&mut builder, &output, &cancel)?);
    let root = output
        .join("generations")
        .join(session.status()?.generation.ok_or("map generation")?)
        .join("guide");
    let page = fs::read_to_string(root.join("map/index.html"))?;
    assert!(page.contains("Incomplete guide:"));
    assert!(page.contains("id=\"outcome-home\""));
    assert!(!page.contains("absent.bin"));
    let catalog: Value = serde_json::from_slice(&fs::read(output.join("editor-session.json"))?)?;
    let map_page =
        |row: &&Value| row.get("destination").and_then(Value::as_str) == Some("map/index.html");
    let markdown = catalog
        .get("markdown")
        .and_then(Value::as_array)
        .and_then(|rows| rows.iter().find(map_page))
        .ok_or("map Markdown")?;
    assert_eq!(
        markdown.get("source_artifact"),
        Some(&json!(format!("docs-{}", sha256(b"original/docs/map.md"))))
    );
    let index: Value = serde_json::from_slice(&fs::read(root.join("regen-site.json"))?)?;
    let report = index
        .get("page_reports")
        .and_then(Value::as_array)
        .and_then(|rows| rows.iter().find(map_page))
        .and_then(|row| row.pointer("/report/destination"))
        .and_then(Value::as_str)
        .ok_or("map page report")?;
    let decoded = site::page_report::decode(
        &fs::read(root.join(report))?,
        &site::SiteCapacity::DOCUMENTATION.limits(),
    )?;
    let template = fs::read_to_string(source.join("libraries/regen-docs/templates/page.html"))?;
    verify_map_origins(&decoded, markdown, map, &template)?;

    for malformed in [
        map.replacen("## Guide stations", "> [!NOTE]\r\n> ## Guide stations", 1),
        map.replace(
            "## Before you start",
            "## Guide stations\r\n\r\n## Before you start",
        ),
        map.replace(
            "## Before you start",
            "```text\r\n## Before you start\r\n```",
        ),
    ] {
        fs::write(source.join("docs/map.md"), malformed)?;
        assert!(!session.rebuild(&mut builder, &output, &cancel)?);
        assert_eq!(session.status()?.latest_attempt, "failed");
    }
    fs::write(source.join("docs/map.md"), map)?;

    // Without a reading table, the station list is ordinary article content.
    fs::write(source.join("README.md"), "# Home\n")?;
    assert!(session.rebuild(&mut builder, &output, &cancel)?);
    let generation = session.status()?.generation.ok_or("plain generation")?;
    let plain = session.respond("GET", &format!("/g/{generation}/guide/map/index.html"))?;
    let plain = std::str::from_utf8(&plain.body)?;
    assert!(plain.contains("<h2 id=\"guide-stations\">Guide stations</h2>"));
    assert!(plain.contains("absent.bin"));
    assert!(!plain.contains("class=\"route-map\""));
    Ok(())
}

fn verify_map_origins(
    decoded: &Value,
    markdown: &Value,
    map: &str,
    template: &str,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let rows = decoded
        .pointer("/page/navigation")
        .and_then(Value::as_array)
        .ok_or("targets")?;
    let elements = decoded
        .pointer("/page/elements")
        .and_then(Value::as_array)
        .ok_or("elements")?;
    let template_digest = sha256(template.as_bytes());
    let bound_template = |target: &Value| {
        let [id] = target.get("template")?.as_array()?.as_slice() else {
            return None;
        };
        let span = elements
            .iter()
            .find(|e| e.get("id") == Some(id))?
            .pointer("/origin/span")?;
        if span.get("sha256")?.as_str()? != template_digest {
            return None;
        }
        let offset = |key: &str| usize::try_from(span.get(key)?.as_u64()?).ok();
        template.get(offset("start")?..offset("end")?)
    };
    let summary = rows
        .iter()
        .find(|row| bound_template(row) == Some("<summary data-icon=\"terminal\">"))
        .ok_or("agent disclosure template")?;
    assert_eq!(summary.get("tag"), Some(&json!("summary")));
    assert_eq!(summary.get("content"), Some(&json!([])));
    let ranges = markdown
        .get("ranges")
        .and_then(Value::as_array)
        .ok_or("article ranges")?;
    let opening = "/data/map_opening";
    let body = "/data/body";
    let expected = [
        ("h1", opening, "# Choose a task on the map\r\n"),
        ("p", opening, "Start 𝛂 [here](../README.md).\r\n"),
        ("a", opening, "[here](../README.md)"),
        ("h2", body, "## Before you start\r\n"),
        ("p", body, "Read [this](../README.md).\r\n"),
        ("a", body, "[this](../README.md)"),
        ("h2", body, "## For coding agents and integrators\r\n"),
        ("ul", body, "- [Agents](agents.md)\r\n"),
        ("li", body, "- [Agents](agents.md)\r\n"),
        ("a", body, "[Agents](agents.md)"),
    ];
    assert_eq!(ranges.len(), expected.len());
    for (range, (tag, pointer, text)) in ranges.iter().zip(expected) {
        let path = range.get(0).and_then(Value::as_str).ok_or("DOM path")?;
        let start = map.find(text).ok_or("authored span")?;
        assert_eq!(
            range,
            &json!([path, tag, pointer, start, start + text.len()])
        );
        let parts = path
            .split('.')
            .map(str::parse::<usize>)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let path = json!(parts);
        let target = rows
            .iter()
            .find(|row| row.get("path") == Some(&path))
            .ok_or("article target")?;
        assert_eq!(target.get("tag"), Some(&json!(tag)));
        let expression = if pointer == opening {
            "{{ page.data.map_opening | safe }}"
        } else {
            "{{ page.data.body | safe }}"
        };
        assert_eq!(bound_template(target), Some(expression));
    }
    Ok(())
}

#[test]
fn live_catalog_joins_authored_markdown_to_the_verified_native_page()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile_directory(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos(),
    );
    let [source, inputs, output] =
        ["originals", "selection", "private"].map(|p| directory.0.join(p));
    fs::create_dir(&inputs)?;
    fs::create_dir_all(output.join("generations"))?;
    precision_shell(&source)?;
    let sample = concat!(
        "# Shared guide\r\n\r\nFirst 𝛂 and [same](#shared-guide).\r\n\r\n",
        "Another [same](#shared-guide) with **weight**.\r\n\r\n- One `value`\r\n- Two\r\n\r\n",
        "| Part | Value |\r\n| --- | --- |\r\n| Key | Mixed |\r\n"
    );
    fs::write(source.join("index.md"), sample)?;
    fs::write(
        source.join("diagrams.md"),
        concat!(
            "# Start\r\n\r\n```rust\r\nlet x = 1;\r\n```\r\n\r\n",
            "After *this **mark***, [![*icon*](dot.svg)](#start).\r\n\r\n- [x] Done\r\n"
        ),
    )?;
    fs::write(
        source.join("dot.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg"><circle r="1"/></svg>"#,
    )?;
    fs::write(source.join("copy.md"), "Text before.\n")?;
    fs::write(
        source.join("glossary.md"),
        concat!(
            "\u{feff}Başlık\r\n\r\n[[packet|𝛂]], [term](term:packet).\r\n\r\n",
            "| One | Two |\r\n| --- | --- |\r\n| [[packet|𝛂]] | `X` |\r\n\r\n",
            "```regen-include\r\npiece\r\n```\r\n"
        ),
    )?;
    fs::write(
        source.join("part.md"),
        "## Included\n\n[term](term:packet).\n",
    )?;
    fs::write(
        inputs.join("pages.json"),
        encode(&json!([
            {"source":"index.md","title":"Shared","slug":"","id":"home"},
            {"source":"copy.md","title":"Copy","slug":"copy","id":"copy"},
            {"source":"glossary.md","title":"Glossary","slug":"glossary","id":"terms"},
            {"source":"diagrams.md","title":"Diagrams","slug":"diagrams","id":"diagrams"}
        ]))?,
    )?;
    fs::write(
        inputs.join(SETTINGS),
        encode(&json!({
            "format":SETTINGS_FORMAT,"missing_links":"placeholder","includes":{"piece":{"source":"part.md"}}
        }))?,
    )?;
    let mut builder = GuideBuilder::new(&source, Some(&inputs), None, None, "precision", &output)?
        .glossary(Some(GlossarySelection {
            source: "glossary.json".into(),
            page: "terms".into(),
        }))
        .select(generation(None, Records::Complete)?, Records::Complete);
    let session = service::Session::development("precision", service::Limits::documentation())?
        .with_diagnostics(|error| eprintln!("{error:?}"));
    let cancel = regen_dev::watch::Cancel::default();
    assert!(session.rebuild(&mut builder, &output, &cancel)?);
    let generation = session.status()?.generation.ok_or("generation")?;
    let root = output.join("generations").join(&generation);
    let read = || -> std::result::Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::from_slice(&fs::read(
            output.join("editor-session.json"),
        )?)?)
    };
    let catalog = read()?;
    assert_eq!(
        catalog.get("format"),
        Some(&json!("regen.editor-session/3"))
    );
    assert_eq!(catalog.get("generation"), Some(&json!(generation)));
    assert_eq!(catalog.get("site_id"), Some(&json!("regen-documentation")));
    assert_eq!(catalog.get("live"), Some(&json!(true)));
    let pages = catalog
        .get("markdown")
        .and_then(Value::as_array)
        .ok_or("private ranges")?;
    let [diagrams, glossary, home] = pages.as_slice() else {
        return Err("untraced or transformed page in catalog".into());
    };
    let body = "/data/body";
    // The independently counted half-open UTF-8 offsets include the original
    // CRLFs. Equal links, text nodes between siblings, and the table wrapper
    // all affect which source a user opens.
    assert_eq!(
        home,
        &json!({
            "destination":"index.html","source_artifact":format!("docs-{}",sha256(b"original/index.md")),
            "ranges":[
                ["1.1.0.1.0","h1",body,0,16],
                ["1.1.0.1.2","p",body,18,57],["1.1.0.1.2.1","a",body,33,54],
                ["1.1.0.1.4","p",body,59,107],["1.1.0.1.4.1","a",body,67,88],
                ["1.1.0.1.4.3","strong",body,94,104],
                ["1.1.0.1.6","ul",body,109,133],["1.1.0.1.6.1","li",body,109,124],
                ["1.1.0.1.6.1.1","code",body,115,122],["1.1.0.1.6.3","li",body,124,133],
                ["1.1.0.1.8.0","table",body,133,183],["1.1.0.1.8.0.0","thead",body,133,151],
                ["1.1.0.1.8.0.0.0","tr",body,133,151],["1.1.0.1.8.0.0.0.0","th",body,134,140],
                ["1.1.0.1.8.0.0.0.1","th",body,141,148],["1.1.0.1.8.0.1.1","tr",body,166,183],
                ["1.1.0.1.8.0.1.1.0","td",body,167,172],["1.1.0.1.8.0.1.1.1","td",body,173,180]
            ]
        })
    );
    assert_eq!(
        diagrams,
        &json!({
            "destination":"diagrams/index.html","source_artifact":format!("docs-{}",sha256(b"original/diagrams.md")),
            "ranges":[
                ["1.1.0.1.0","h1",body,0,9],["1.1.0.1.2","pre",body,11,35],
                ["1.1.0.1.2.0","code",body,11,35],["1.1.0.1.4","p",body,39,93],
                ["1.1.0.1.4.1","em",body,45,60],["1.1.0.1.4.1.1","strong",body,51,59],
                ["1.1.0.1.4.3","a",body,62,90],["1.1.0.1.4.3.0","img",body,63,81],
                ["1.1.0.1.6","ul",body,95,107],["1.1.0.1.6.1","li",body,95,107],
                ["1.1.0.1.6.1.0","input",body,97,100]
            ]
        })
    );
    let entries = glossary
        .get("ranges")
        .and_then(Value::as_array)
        .ok_or("glossary")?;
    let tags = |tag: &str| {
        entries
            .iter()
            .filter(|r| r.get(1).and_then(Value::as_str) == Some(tag))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(tags("a"), [json!(["1.1.0.1.2.2", "a", body, 32, 51])]);
    assert_eq!(
        tags("code"),
        [json!(["1.1.0.1.4.0.1.1.1.0", "code", body, 106, 109])]
    );
    assert!(tags("h2").is_empty(), "included or generated heading");
    assert!(fs::read_to_string(root.join("guide/copy/index.html"))?.contains("Text after."));
    assert!(
        fs::read_to_string(root.join("guide/diagrams/index.html"))?.contains("class=\"tk-kw\"")
    );
    verify_page_binding(&catalog, &root, sample)?;
    assert_eq!(
        session
            .respond("GET", &format!("/g/{generation}/editor-session.json"))?
            .status,
        404
    );

    // Rebuilding inserts a synthetic warning before the authored paragraph.
    // The placeholder and its label have no Markdown start tag of their own.
    let changed = "Missing [file](absent.bin).\r\n";
    fs::write(source.join("index.md"), changed)?;
    assert!(session.rebuild(&mut builder, &output, &cancel)?);
    let next = read()?;
    assert_ne!(next.get("generation"), catalog.get("generation"));
    assert_eq!(
        next.pointer("/markdown/2/ranges"),
        Some(&json!([["1.1.0.1.2", "p", body, 0, changed.len()]]))
    );

    // No construct is attributable to the host when it only embeds a fragment.
    fs::write(source.join("index.md"), "```regen-include\npiece\n```\n")?;
    fs::write(source.join("part.md"), "## Included only\n")?;
    fs::write(
        inputs.join("pages.json"),
        encode(&json!([
            {"source":"index.md","title":"Shared","slug":"","id":"home"}
        ]))?,
    )?;
    builder = builder.glossary(None);
    assert!(session.rebuild(&mut builder, &output, &cancel)?);
    let indirect = read()?;
    assert_eq!(
        indirect.get("format"),
        Some(&json!("regen.editor-session/3"))
    );
    assert_eq!(indirect.get("markdown"), Some(&json!([])));
    Ok(())
}

fn verify_page_binding(
    catalog: &Value,
    root: &Path,
    sample: &str,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let site = root.join("guide");
    let bytes = fs::read(site.join("regen-site.json"))?;
    assert_eq!(
        catalog.pointer("/report/sha256"),
        Some(&json!(sha256(&bytes)))
    );
    let index: Value = serde_json::from_slice(&bytes)?;
    let entry = |key: &str| {
        index
            .get(key)?
            .as_array()?
            .iter()
            .find(|r| r.get("destination").and_then(Value::as_str) == Some("index.html"))
    };
    let page = entry("payloads").ok_or("home payload")?;
    assert_eq!(
        page.pointer("/artifact/sha256"),
        Some(&json!(sha256(&fs::read(site.join("index.html"))?)))
    );
    let report = entry("page_reports")
        .and_then(|row| row.get("report"))
        .ok_or("home report")?;
    let shard = fs::read(
        site.join(
            report
                .get("destination")
                .and_then(Value::as_str)
                .ok_or("shard")?,
        ),
    )?;
    assert_eq!(
        report.pointer("/artifact/sha256"),
        Some(&json!(sha256(&shard)))
    );
    let decoded = site::page_report::decode(&shard, &site::SiteCapacity::DOCUMENTATION.limits())?;
    let rows = decoded
        .pointer("/page/navigation")
        .and_then(Value::as_array)
        .ok_or("navigation")?;
    let main = rows
        .iter()
        .find(|r| r.get("tag") == Some(&json!("main")))
        .ok_or("main")?;
    assert_eq!(
        main.get("content").and_then(Value::as_array).map(Vec::len),
        Some(2)
    );
    assert_eq!(
        main.get("text").and_then(Value::as_array).map(Vec::len),
        Some(1)
    );
    let link = rows
        .iter()
        .find(|r| r.get("path") == Some(&json!([1, 1, 0, 1, 4, 1])))
        .ok_or("second link")?;
    assert_eq!(link.get("tag"), Some(&json!("a")));
    assert_eq!(link.get("text"), Some(&json!([])));
    let owner = decoded
        .pointer("/page/elements")
        .and_then(Value::as_array)
        .ok_or("elements")?
        .iter()
        .find(|e| e.get("id") == link.pointer("/content/0"))
        .ok_or("link origin")?;
    let input = fs::read(root.join("native-inputs/pages/home.json"))?;
    assert_eq!(owner.pointer("/origin/pointer"), Some(&json!("/data/body")));
    assert_eq!(
        owner.pointer("/origin/span/sha256"),
        Some(&json!(sha256(&input)))
    );
    let normalized: Value = serde_json::from_slice(&input)?;
    assert_eq!(
        normalized.pointer("/data/planned_route"),
        catalog.pointer("/markdown/2/destination")
    );
    assert_eq!(
        normalized.pointer("/data/source_artifact"),
        catalog.pointer("/markdown/2/source_artifact")
    );
    assert_eq!(
        normalized.pointer("/data/source_sha256"),
        Some(&json!(sha256(sample.as_bytes())))
    );
    assert_eq!(
        fs::read(site.join("assets/source/index.md.txt"))?,
        sample.as_bytes()
    );
    Ok(())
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
fn supplementary_source_rejects_redirect(make_link: impl FnOnce(&Path, &Path)) {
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
    .unwrap()
    .select(
        generation(None, Records::Complete).unwrap(),
        Records::Complete,
    );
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
fn development_session_inspects_sources_only_on_request_under_one_selected_capacity()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or("missing renderer root")?;
    let build = |name: &str,
                 selection: site::Generation,
                 evidence: Records|
     -> std::result::Result<_, Box<dyn std::error::Error>> {
        let directory = Directory(std::env::temp_dir().join(format!(
            "regen-guide-selection-{name}-{}-{nonce}",
            std::process::id()
        )));
        fs::create_dir(&directory.0)?;
        let source = directory.0.join("originals");
        let inputs = directory.0.join("controls");
        let output = directory.0.join("development");
        for path in [&source, &inputs, &output] {
            fs::create_dir(path)?;
        }
        fs::create_dir(output.join("generations"))?;
        fs::write(source.join("README.md"), "# Selected\n\nNative document.\n")?;
        fs::write(
            inputs.join("pages.json"),
            encode(&json!([{"source":"README.md","title":"Guide","slug":"","id":"home"}]))?,
        )?;
        let mut builder = GuideBuilder::new(
            &source,
            Some(&inputs),
            Some(renderer),
            None,
            "guide-test",
            &output,
        )?
        .select(selection, evidence);
        let session =
            service::Session::development("guide-test", service::Limits::documentation())?;
        let cancel = regen_dev::watch::Cancel::default();
        assert!(session.rebuild(&mut builder, &output, &cancel)?, "{name}");
        let generation = session.status()?.generation.ok_or("missing generation")?;
        Ok((directory, output, session, generation, builder))
    };
    let get = |session: &service::Session, generation: &str, path: &str| {
        session.respond("GET", &format!("/g/{generation}/{path}"))
    };
    // Default: pages only. No records are rendered, kept or served, and no
    // editor catalog names a location.
    let (_plain_directory, plain_output, plain, generation_of, _) =
        build("plain", generation(None, Records::None)?, Records::None)?;
    assert_eq!(get(&plain, &generation_of, "guide/index.html")?.status, 200);
    for record in [
        "guide/regen-site.json",
        "guide/offline-packet.json",
        "adapter.json",
        "native-inputs/site.json",
    ] {
        assert_eq!(get(&plain, &generation_of, record)?.status, 404, "{record}");
        assert!(
            !plain_output
                .join(format!("generations/{generation_of}/{record}"))
                .exists(),
            "{record}"
        );
    }
    assert!(
        !plain_output
            .join(format!(
                "generations/{generation_of}/guide/regen-site-pages"
            ))
            .exists()
    );
    assert!(!plain_output.join("editor-session.json").exists());

    // Source inspection on request: the large capacity documentation always
    // ran under, complete records kept privately and a catalog for the generation.
    let (_full_directory, full_output, full, full_generation, _) = build(
        "full",
        generation(None, Records::Complete)?,
        Records::Complete,
    )?;
    assert_eq!(
        get(&full, &full_generation, "guide/regen-site.json")?.status,
        404
    );
    let generation_dir = full_output.join("generations").join(&full_generation);
    let index: Value =
        serde_json::from_slice(&fs::read(generation_dir.join("guide/regen-site.json"))?)?;
    assert_eq!(
        index["generation"]["capacity"],
        "regen.site-capacity.large/2"
    );
    assert_eq!(
        index["generation"]["limits"],
        serde_json::to_value(regen_core::capacity::SiteCapacity::DOCUMENTATION.limits())?
    );
    assert_eq!(index["generation"]["mode"], "full");
    let adapter: Value = serde_json::from_slice(&fs::read(generation_dir.join("adapter.json"))?)?;
    assert_eq!(
        adapter
            .pointer("/generation/limits/report_bytes")
            .and_then(Value::as_u64),
        Some(268_435_456)
    );
    let catalog: Value =
        serde_json::from_slice(&fs::read(full_output.join("editor-session.json"))?)?;
    assert_eq!(catalog["live"], true);
    assert_eq!(catalog["generation"], full_generation);

    let report = index
        .pointer("/page_reports/0/report/destination")
        .and_then(Value::as_str)
        .ok_or("guide page report")?;
    let shard = site::page_report::decode(
        &fs::read(generation_dir.join("guide").join(report))?,
        &site::SiteCapacity::DOCUMENTATION.limits(),
    )?;
    let targets = shard
        .pointer("/page/navigation")
        .and_then(Value::as_array)
        .ok_or("navigation")?;
    let heading = targets
        .iter()
        .find(|row| row.get("tag").and_then(Value::as_str) == Some("h1"))
        .ok_or("heading")?;
    let elements = shard
        .pointer("/page/elements")
        .and_then(Value::as_array)
        .ok_or("elements")?;
    let owner = |key| {
        let [id] = heading.get(key)?.as_array()?.as_slice() else {
            return None;
        };
        elements
            .iter()
            .find(|row| row.get("id") == Some(id))?
            .get("origin")
    };
    let content = owner("content").ok_or("missing Markdown document")?;
    assert_eq!(content.get("pointer"), Some(&json!("/data/body")));
    assert_eq!(
        content.pointer("/span/artifact_id"),
        index
            .get("resources")
            .and_then(Value::as_array)
            .and_then(|rows| rows
                .iter()
                .find(|row| row.get("logical_name") == Some(&json!("pages/home.json"))))
            .and_then(|row| row.pointer("/artifact/id"))
    );
    assert_eq!(
        heading.get("text"),
        Some(&json!([])),
        "a whole document is not a direct text emit"
    );
    let span = owner("template")
        .and_then(|origin| origin.get("span"))
        .ok_or("template span")?;
    let offset = |key| {
        span.get(key)
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
    };
    let template = fs::read(renderer.join("libraries/regen-docs/templates/page.html"))?;
    assert_eq!(
        template.get(offset("start").ok_or("start")?..offset("end").ok_or("end")?),
        Some(b"{{ page.data.body | safe }}".as_slice())
    );

    // The bounded capacity stays selectable: one selection for the build and
    // its catalog, recorded as the capacity actually used.
    let (bounded_directory, bounded_output, _bounded, generation, _) = build(
        "bounded",
        generation(Some("bounded"), Records::Complete)?,
        Records::Complete,
    )?;
    let report_path = format!("generations/{generation}/guide/regen-site.json");
    let index: Value = serde_json::from_slice(&fs::read(bounded_output.join(&report_path))?)?;
    assert_eq!(
        index["generation"]["capacity"],
        "regen.site-capacity.bounded/2"
    );
    assert_eq!(index["generation"]["limits"]["report_bytes"], 16_777_216);
    assert!(bounded_output.join("editor-session.json").exists());

    // The catalog's capture ceiling refuses the real index before opening its
    // report shards. Its diagnostic names the exact byte shortfall.
    let observed = fs::metadata(bounded_output.join(&report_path))?.len();
    let source_roots =
        BTreeMap::from([("originals".into(), bounded_directory.0.join("originals"))]);
    let catalog_limits = Limits {
        report_bytes: observed - 1,
        ..Limits::bounded()
    };
    let Err(error) = regen_dev::editor::create(
        &CatalogRequest {
            session_id: "guide-test",
            generation: &generation,
            live: true,
            report_root: &bounded_output,
            report_path: &report_path,
            source_roots: &source_roots,
            sources: &BTreeMap::new(),
        },
        &catalog_limits,
    ) else {
        return Err("editor accepted an index exceeding its capture ceiling".into());
    };
    let diagnostic = inspection_refusal(&error).to_string();
    assert!(
        diagnostic
            .starts_with("regen: warning: source inspection is not available for this generation:")
    );
    assert_eq!(
        diagnostic
            .matches("https://regen.critx.ai/guide/workload-size/")
            .count(),
        1
    );
    eprintln!("{diagnostic}");
    for expected in [
        format!(
            "editor index {report_path}: observed {observed} bytes, allowed {}",
            observed - 1
        ),
        "--capacity bounded".into(),
        "split the guide".into(),
        "--evidence none".into(),
    ] {
        assert!(diagnostic.contains(&expected), "{diagnostic}");
    }
    assert!(!diagnostic.contains("--evidence summary"), "{diagnostic}");

    // Exceed the retained provenance budget across several modest pages.
    // The updated pages are still served and the old catalog is withdrawn.
    let limits = Limits::bounded();
    let (small_directory, small_output, small, before, mut builder) =
        build("small", site::Generation::full(&limits), Records::Complete)?;
    assert!(small_output.join("editor-session.json").is_file());
    let page = format!(
        "# After the edit\n\nChanged guide text.\n\n{}",
        "x\n\n".repeat(14_000)
    );
    let mut pages = Vec::new();
    for i in 0..36 {
        let id = format!("page-{i}");
        let (source, slug) = if i == 0 {
            ("README.md".to_owned(), "")
        } else {
            (format!("{id}.md"), id.as_str())
        };
        fs::write(small_directory.0.join("originals").join(&source), &page)?;
        pages.push(json!({"source": source, "title": id, "slug": slug, "id": id}));
    }
    fs::write(
        small_directory.0.join("controls/pages.json"),
        encode(&pages)?,
    )?;
    assert!(small.rebuild(
        &mut builder,
        &small_output,
        &regen_dev::watch::Cancel::default()
    )?);
    let status = small.status()?;
    let after = status.generation.ok_or("missing updated generation")?;
    assert_ne!(after, before);
    assert_eq!(status.latest_attempt, "installed");
    let page = get(&small, &after, "guide/index.html")?;
    assert!(String::from_utf8_lossy(&page.body).contains("Changed guide text."));
    assert!(!small_output.join("editor-session.json").exists());
    let diagnostic = builder
        .last_inspection_refusal
        .as_deref()
        .ok_or("no source inspection refusal")?;
    let quantities =
        regex::Regex::new(r"provenance_bytes: observed (\d+) bytes; allowed (\d+) bytes")?;
    let (_, [observed, allowed]) = quantities
        .captures(diagnostic)
        .ok_or_else(|| format!("no retained provenance quantities in {diagnostic}"))?
        .extract();
    assert_eq!(allowed.parse::<u64>()?, limits.memory_bytes / 4);
    assert!(observed.parse::<u64>()? > allowed.parse::<u64>()?);
    assert!(diagnostic.contains("--capacity large"), "{diagnostic}");
    assert!(diagnostic.contains("--evidence none"), "{diagnostic}");
    assert!(!diagnostic.contains("--evidence summary"), "{diagnostic}");

    // The removed generation modes are refused with their replacement, and
    // a summary has no place in these builds.
    let arguments = BTreeMap::from([
        (
            "source-root".to_owned(),
            renderer
                .to_str()
                .ok_or("non-UTF-8 renderer root")?
                .to_owned(),
        ),
        (
            "output".to_owned(),
            bounded_output
                .join("unused")
                .into_os_string()
                .into_string()
                .map_err(|_| "non-UTF-8 output path")?,
        ),
        ("session".to_owned(), "guide-test".to_owned()),
    ]);
    for (mode, replacement) in [
        ("quick", "--evidence none"),
        ("dev", "--evidence complete"),
        ("full", "--evidence complete"),
    ] {
        let mut removed = arguments.clone();
        removed.insert("mode".to_owned(), mode.to_owned());
        let Err(error) = run(&removed) else {
            return Err(format!("accepted removed mode {mode}").into());
        };
        assert_eq!(error.code, "removed_option");
        assert!(
            error.message.contains(replacement),
            "{mode}: {}",
            error.message
        );
    }
    for (name, value) in [
        ("evidence", "summary"),
        ("evidence", "full"),
        ("capacity", "huge"),
    ] {
        let mut unknown = arguments.clone();
        unknown.insert(name.to_owned(), value.to_owned());
        assert!(run(&unknown).is_err(), "{name}");
    }
    assert!(!bounded_output.join("unused").exists());
    Ok(())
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
        home.contains(
            r#"<a class="site-title" href=".&#x2F;index.html">Development guidelines</a>"#
        ),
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

#[test]
fn discovery_without_diagram_layout_finds_the_same_sources_in_this_guide() {
    // The guide's own sources: its derived selection, every page, include,
    // glossary, showcase and attachment. Discovery reads the same files, with
    // the same bytes, whether or not it lays the diagram books out.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let generation = generation(None, Records::None).unwrap();
    let discover = |layout: bool| {
        let inputs = Inputs::discovery();
        let topology = select(root, &inputs, &generation.limits, "docs/guide-pages.json").unwrap();
        let argument = root.as_os_str().to_owned();
        run_memoised(
            &[argument.clone(), argument.clone(), argument],
            &generation,
            Records::None,
            None,
            topology.glossary.as_ref(),
            &inputs,
            Pass::Discover { layout },
            &NeverCancel,
            &mut Default::default(),
            None,
        )
        .unwrap();
        (
            inputs.fingerprints().unwrap(),
            inputs.still_absent().unwrap(),
        )
    };
    let laid_out = discover(true);
    let skipped = discover(false);
    assert!(laid_out.0.len() > 100, "{} sources", laid_out.0.len());
    assert_eq!(skipped, laid_out);
}

#[test]
fn live_skill_catalog_keeps_original_utf8_ranges_and_clean_contents()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let sample = concat!(
        "---\r\nname: build\r\ndescription: >\r\n  Build a café\r\n  from source.\r\n",
        "license: MIT\r\nmetadata:\r\n  version: '2'\r\n---\r\n\r\n",
        "# Guide 𝛂\r\n\r\n## Steps\r\n\r\n",
        "<details>\r\n\r\n<summary>Read more</summary>\r\n\r\n",
        "Read [steps](#steps).\r\n\r\n</details>\r\n\r\nAfter.\r\n"
    );
    let (dir, [source, inputs, output, renderer]) =
        super::super::tests::generic_consumer("# Home\n", &[("tools/SKILL.md", sample.as_bytes())]);
    fs::create_dir(dir.0.join("stage/generations"))?;
    fs::write(
        dir.0.join("inputs/pages.json"),
        encode(&json!([
            {"source":"README.md","title":"Home","slug":"","id":"home"},
            {"source":"tools/SKILL.md","title":"Build","slug":"build","id":"build"}
        ]))?,
    )?;
    let output = Path::new(&output);
    let mut builder = GuideBuilder::new(
        Path::new(&source),
        Some(Path::new(&inputs)),
        Some(Path::new(&renderer)),
        None,
        "skill",
        output,
    )?
    .select(generation(None, Records::Complete)?, Records::Complete);
    let session = service::Session::development("skill", service::Limits::documentation())?
        .with_diagnostics(|error| eprintln!("{error:?}"));
    assert!(session.rebuild(&mut builder, output, &regen_dev::watch::Cancel::default())?);
    let root = output
        .join("generations")
        .join(session.status()?.generation.ok_or("generation")?);
    let html = fs::read_to_string(root.join("guide/build/index.html"))?;
    assert!(html.contains(r#"<meta name="description" content="Build a café from source.">"#));
    assert!(html.contains(r#"<code class="skill-id">build</code>"#));
    assert!(html.contains(r#"<article class="cx-flow"><h1 id="guide-𝛂">"#));
    assert!(html.contains(r##"<a href="#steps">Steps</a>"##));
    assert!(html.contains(r#"<details class="guide-disclosure"><summary>Read more</summary>"#));
    assert!(!html.contains("name: build"));
    let page: Value =
        serde_json::from_slice(&fs::read(root.join("native-inputs/pages/build.json"))?)?;
    assert_eq!(page.pointer("/data/skill/version"), Some(&json!("2")));
    let headings = page
        .pointer("/data/contents")
        .and_then(Value::as_array)
        .ok_or("contents")?;
    assert_eq!(headings.len(), 2);
    let catalog: Value = serde_json::from_slice(&fs::read(output.join("editor-session.json"))?)?;
    assert_eq!(
        catalog.get("format"),
        Some(&json!("regen.editor-session/3"))
    );
    assert!(
        catalog
            .get("sources")
            .and_then(Value::as_array)
            .ok_or("sources")?
            .iter()
            .any(|s| s["path"] == "libraries/regen-docs/templates/skill.html")
    );
    assert_eq!(
        catalog.pointer("/markdown/0/destination"),
        Some(&json!("build/index.html"))
    );
    let ranges = catalog
        .pointer("/markdown/0/ranges")
        .and_then(Value::as_array)
        .ok_or("ranges")?;
    let after = ranges.last().ok_or("last paragraph")?;
    assert_eq!(after[1], "p");
    assert_eq!(after[3], sample.find("After.").ok_or("after")?);
    assert_eq!(after[4], sample.len());
    let opening = "<details>\r\n\r\n<summary>Read more</summary>\r\n";
    for (tag, text) in [
        ("h1", "# Guide 𝛂\r\n"),
        ("h2", "## Steps\r\n"),
        ("details", opening),
        ("summary", opening),
        ("p", "Read [steps](#steps).\r\n"),
        ("a", "[steps](#steps)"),
    ] {
        let start = sample.find(text).ok_or("authored span")?;
        let row = ranges.iter().find(|r| r[1] == tag).ok_or(tag)?;
        assert_eq!(row[2], "/data/body");
        assert_eq!(row[3], start);
        assert_eq!(row[4], start + text.len());
        if tag.starts_with('h') {
            let heading = headings
                .iter()
                .find(|h| h["source_start"] == start)
                .ok_or("heading range")?;
            assert_eq!(heading["source_end"], row[4]);
        }
    }
    Ok(())
}
