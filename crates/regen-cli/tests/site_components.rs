// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "site")]
#![expect(
    clippy::indexing_slicing,
    reason = "J-TEST: assignments add named JSON fields to fixture objects built in this test"
)]
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Project(PathBuf);
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Project {
    fn new() -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!(
            "regen-components-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir)?;
        let p = Self(dir);
        p.project(json!({}))?;
        p.write("site/site.json", Self::config().to_string())?;
        p.write("site/shared.json", "{}")?;
        p.write("site/language.json", "{}")?;
        p.write(
            "site/page.json",
            r#"{"title":"Field notes","description":"Notes","data":{}}"#,
        )?;
        p.write("site/page.html",r#"<!doctype html><html><head><title>Notes</title>{% for href in library_stylesheets %}<link rel="stylesheet" href="{{ href }}">{% endfor %}{% for s in library_scripts %}<script type="module" src="{{ s.src }}"></script>{% endfor %}</head><body>{% include "kit/panel.html" %}</body></html>"#)?;
        p.write(
            "kit/panel.html",
            r#"{% import "kit/title.html" as titles %}<main>{{ titles::heading() }}</main>"#,
        )?;
        p.write(
            "kit/title.html",
            r#"{% macro heading() %}Library heading{% endmacro heading %}"#,
        )?;
        p.write("kit/NOTICE.txt", "Original terms")?;
        p.write("kit/base.css", "body { margin: 0; }")?;
        p.write("kit/tabs.js", "export const label = 'tabs';")?;
        p.library(Self::components())?;
        Ok(p)
    }
    fn components() -> Value {
        json!({"base":{"stylesheets":["base.css"]},"title":{"templates":{"title.html":"title.html"}},"panel":{"templates":{"panel.html":"panel.html"},"scripts":[{"path":"tabs.js","kind":"module"}],"requires":["base"]},"unused":{"templates":{"never.html":"missing.html"},"stylesheets":["missing.scss"]}})
    }
    fn config() -> Value {
        json!({"format":"regen.site-config/1","site_id":"notes","site":{"title":"Notes","base_url":"https://example.org/","default_language":"en"},"languages":[{"code":"en","name":"English","direction":"ltr","data":"language.json"}],"pages":[{"translation_id":"home","language":"en","slug":"","template":"page.html","data":"page.json"}],"shared":"shared.json","assets":[],"mode":"offline","adapted_origins":[]})
    }
    fn write(&self, path: &str, data: impl AsRef<[u8]>) -> std::io::Result<()> {
        let file = self.0.join(path);
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(file, data)
    }
    fn project(&self, extra: Value) -> std::io::Result<()> {
        let mut p = json!({"format":"regen.project/2","kind":"site","resources":{},"config":"site.json","input":null,"template":null,"libraries":{"kit":null},"output":"out"});
        if let (Some(p), Some(extra)) = (p.as_object_mut(), extra.as_object()) {
            p.extend(extra.clone());
        }
        self.write("site/regen.project.json", p.to_string())
    }
    fn library(&self, components: Value) -> std::io::Result<()> {
        self.write("kit/library.json",json!({"format":"regen.component-library/1","id":"kit","version":"1.0.0","license":"MIT","notices":["NOTICE.txt"],"scss_load_paths":["styles"],"shell":{"page_template":"panel/panel.html","default_components":["base"]},"components":components}).to_string())
    }
    fn run(&self, args: &[&str]) -> std::io::Result<Output> {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .args(["run", "--root", "site", "--json"])
            .args(args)
            .output()
    }
    fn check(&self, args: &[&str], error: Option<&str>) -> std::io::Result<String> {
        let result = self.run(args)?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.status.success(), error.is_none(), "{text}");
        if let Some(expected) = error {
            assert!(text.contains(expected), "expected {expected}: {text}");
        }
        Ok(text)
    }
    fn output(&self, file: &str) -> PathBuf {
        self.0.join("site/out").join(file)
    }
}
const KIT: &[&str] = &["--library", "kit=kit"];

#[cfg(feature = "evidence-zip")]
#[test]
fn configured_editor_refuses_library_authority_but_accepts_explicit_originals()
-> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    let inspect = |bindings: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&p.0)
            .args([
                "editor-session",
                "--root",
                "site",
                "--report-root",
                "out",
                "--report",
                "regen-site.json",
                "--json",
            ])
            .args(bindings)
            .output()
    };
    let unsupported = || -> Result<(), Box<dyn std::error::Error>> {
        let output = inspect(&["--config", "site.json"])?;
        let failure: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(output.status.code(), Some(3), "{failure}");
        assert_eq!(failure["diagnostics"][0]["code"], "editor_session");
        let message = failure["diagnostics"][0]["message"]
            .as_str()
            .ok_or("message")?;
        assert!(message.contains("does not authorize component libraries"));
        assert!(message.contains("omit --config"));
        assert!(message.contains("--source ARTIFACT_ID=FILE"));
        assert!(!message.contains("--evidence"));
        Ok(())
    };
    // A template import activates the library without an authored use_components.
    p.check(&["--library", "kit=kit", "--evidence", "complete"], None)?;
    unsupported()?;
    let id = format!("source-{}", regen_core::sha256(b"page.json"));
    let explicit = inspect(&["--source", &format!("{id}=page.json")])?;
    let catalog: Value = serde_json::from_slice(&explicit.stdout)?;
    assert!(explicit.status.success(), "{catalog}");
    assert_eq!(catalog["sources"][0]["id"], id);
    assert_eq!(catalog["sources"].as_array().ok_or("sources")?.len(), 1);

    // Check both config declarations independently of the library record.
    p.write(
        "site/page.html",
        "<!doctype html><html><head><title>Notes</title></head><body>Notes</body></html>",
    )?;
    p.project(json!({"libraries":{}}))?;
    p.check(&["--evidence", "complete"], None)?;
    for (field, value) in [
        ("use_components", json!(["kit/panel"])),
        (
            "library_context",
            json!({"libraries":{},"stylesheets":[],"scripts":[]}),
        ),
    ] {
        let mut site = Project::config();
        site[field] = value;
        p.write("site/site.json", site.to_string())?;
        unsupported()?;
    }
    Ok(())
}

#[test]
fn external_closure_is_portable_pruned_and_ordered() -> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    let mut c = Project::components();
    c["panel"]["stylesheets"] = json!(["base.css", "panel.css"]);
    c["panel"]["assets"] = json!([{"source":"picture.txt","destination":"img/photo.txt"}]);
    p.library(c)?;
    p.write("kit/panel.css", "main { color: red; }")?;
    p.write("kit/picture.txt", "photo")?;
    let alias = format!("kit={}", p.0.join("kit").display());
    let report = p.check(&["--library", &alias, "--evidence", "summary"], None)?;
    assert!(!p.0.join("site/.regen-stage-out.pages").try_exists()?);
    let html = fs::read_to_string(p.output("index.html"))?;
    for value in [&html, &report] {
        assert!(!value.contains(&p.0.to_string_lossy().to_string()));
        assert!(!value.contains("missing.scss"));
    }
    assert!(
        html.contains("Library heading") && html.contains("tabs.js"),
        "{html}"
    );
    assert_eq!(html.matches("base.css").count(), 1);
    assert!(html.find("base.css") < html.find("panel.css"));
    assert_eq!(
        fs::read(p.output("assets/libraries/kit/notices/NOTICE.txt"))?,
        b"Original terms"
    );
    assert_eq!(
        fs::read(p.output("assets/libraries/kit/img/photo.txt"))?,
        b"photo"
    );
    p.check(&["--libraries-root", "."], None)?;
    Ok(())
}
#[test]
fn invalid_project_overrides_do_not_replace_a_site() -> std::io::Result<()> {
    let p = Project::new()?;
    p.check(KIT, None)?;
    let page = p.output("index.html");
    let installed = fs::read(&page)?;
    for (options, reason) in [
        (&["--library", "kit="][..], "NAME=VALUE"),
        (&["--library", "1kit=kit"], "invalid or duplicate"),
        (
            &["--library", "kit=kit", "--library", "kit=other"],
            "duplicate --library",
        ),
        (
            &["--limit", "max_pages=1", "--limit", "max_pages=2"],
            "duplicate --limit",
        ),
        (
            &["--limit", "max_pages=0"],
            "limits.max_pages must be positive",
        ),
        (&["--limit", "max_resources=8KiB"], "KEY=INTEGER"),
        (&[], "--library kit=PATH"),
    ] {
        let message = p.check(options, Some(reason))?;
        assert!(!message.contains("https://regen.critx.ai/guide/workload-size/"));
        assert_eq!(fs::read(&page)?, installed);
    }
    Ok(())
}

#[test]
fn tracked_escape_cycle_and_export_collisions_fail_before_installation() -> std::io::Result<()> {
    let p = Project::new()?;
    for path in ["../kit", "/tmp/kit", "a/../kit"] {
        p.project(json!({"libraries":{"kit":path}}))?;
        let message = p.check(KIT, Some("project_library_path"))?;
        assert!(message.contains("--library"));
    }
    p.project(json!({"resources":{"kit/panel.html":"page.html"}}))?;
    p.check(KIT, Some("component_template_collision"))?;
    p.project(json!({}))?;
    let mut c = Project::components();
    c["base"]["requires"] = json!(["panel"]);
    p.library(c)?;
    p.check(KIT, Some("component_library_cycle"))?;
    assert!(!p.output("index.html").exists());
    Ok(())
}
#[test]
fn page_and_resource_overrides_apply_after_project_values() -> std::io::Result<()> {
    let p = Project::new()?;
    let mut site = Project::config();
    site["pages"].as_array_mut().ok_or_else(||std::io::Error::other("pages"))?.push(json!({"translation_id":"second","language":"en","slug":"next","template":"page.html","data":"page.json"}));
    p.write("site/site.json", site.to_string())?;
    p.project(json!({"limits":{"max_pages":1,"max_resources":1},"resources":{"page.html":"page.html","page.json":"page.json"}}))?;
    p.check(KIT, Some("limits.max_resources"))?;
    p.check(
        &["--library", "kit=kit", "--limit", "max_resources=50"],
        Some("limits.max_pages"),
    )?;
    p.check(
        &[
            "--library",
            "kit=kit",
            "--limit",
            "max_resources=50",
            "--limit",
            "max_pages=2",
        ],
        None,
    )?;
    assert!(p.output("next/index.html").is_file());
    p.check(&["--limit", "unknown=4"], Some("unknown limits.unknown"))?;
    Ok(())
}
#[test]
fn scss_is_compiled_before_compaction_and_addressing() -> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    let mut c = Project::components();
    c["panel"]["stylesheets"] = json!(["theme.scss", "_partial.scss"]);
    p.library(c)?;
    p.write("kit/styles/_tokens.scss", "$ink: #123456;")?;
    p.write(
        "kit/theme.scss",
        r#"@use "kit/tokens" as t; .panel { color: t.$ink; }"#,
    )?;
    let mut site = Project::config();
    site["asset_addresses"] = json!("content");
    site["minify"] = json!({"css":true});
    site["assets"] = json!([{"resource":"custom.sass","destination":"assets/custom.css"}]);
    p.write("site/site.json", site.to_string())?;
    p.write(
        "site/custom.sass",
        "@use 'kit/tokens' as palette\nh1\n  color: palette.$ink\n",
    )?;
    if !cfg!(feature = "scss") {
        assert!(
            p.check(KIT, Some("scss_unavailable"))?
                .contains("--features scss")
        );
        return Ok(());
    }
    p.check(KIT, None)?;
    let mut group = fs::read_dir(p.output("assets"))?;
    let entry = group.next().ok_or("missing addressed assets")??;
    assert_eq!(entry.file_name().len(), 64);
    for filename in ["libraries/kit/theme.css", "custom.css"] {
        let css = fs::read_to_string(entry.path().join(filename))?;
        assert!(
            css.contains("color:#123456") && !css.contains("@use"),
            "{css}"
        );
    }
    assert!(!entry.path().join("libraries/kit/_partial.css").exists());
    p.write("kit/theme.scss", "@use '../site/private';")?;
    p.write("site/private.scss", ".secret { color: blue; }")?;
    p.check(KIT, Some("scss_compile"))?;
    Ok(())
}
#[cfg(all(feature = "scss", feature = "evidence-zip"))]
#[test]
fn site_evidence_binds_workspace_files_before_compilation() -> Result<(), Box<dyn std::error::Error>>
{
    let p = Project::new()?;
    let mut site = Project::config();
    site["assets"] = json!([{"resource":"custom.scss","destination":"assets/custom.css"}]);
    p.write("site/site.json", serde_json::to_vec_pretty(&site)?)?;
    p.write("site/custom.scss", "$ink: red; h1 { color: $ink; }")?;
    let runs = p.0.join("site/.regen/runs/out");
    p.check(&["--library", "kit=kit", "--evidence", "summary"], None)?;
    let summary: Value = serde_json::from_slice(&fs::read(runs.join("regen-summary.json"))?)?;
    p.check(&["--library", "kit=kit", "--evidence", "complete"], None)?;
    let mut archive = regen_core::evidence::read::Archive::open(fs::File::open(
        runs.join("regen-evidence.zip"),
    )?)?;
    let mut bytes = Vec::new();
    archive.read("manifest.json", &mut bytes)?;
    let manifest: Value = serde_json::from_slice(&bytes)?;
    let mut rows = Vec::new();
    for input in manifest["inputs"].as_array().ok_or("inputs")? {
        let key = input["key"].as_str().ok_or("key")?;
        let path = key
            .strip_prefix("library:")
            .map_or_else(|| p.0.join("site").join(key), |file| p.0.join(file));
        let source = fs::read(path)?;
        let digest = regen_core::sha256(&source);
        assert_eq!(input["sha256"], digest, "{key}");
        assert_eq!(input["bytes"], source.len());
        rows.push((&input["role"], key, source.len(), digest));
    }
    for (role, key) in [
        ("configuration", "site.json"),
        ("resource", "custom.scss"),
        ("resource", "library:kit/base.css"),
    ] {
        assert!(rows.iter().any(|r| r.0 == role && r.1 == key), "{key}");
    }
    assert_eq!(
        summary["inputs"]["set_sha256"],
        regen_core::sha256(&serde_json::to_vec(&rows)?)
    );
    Ok(())
}

#[cfg(feature = "scss")]
#[test]
fn nested_sass_imports_stay_within_each_root() -> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    let mut c = Project::components();
    c["panel"]["stylesheets"] = json!(["nested/theme.scss"]);
    p.library(c)?;
    let mut site = Project::config();
    site["assets"] = json!([{"resource":"nested/theme.scss","destination":"assets/custom.css"}]);
    p.write("site/site.json", site.to_string())?;
    for (root, color) in [("kit", "red"), ("site", "blue")] {
        p.write(
            &format!("{root}/nested/theme.scss"),
            "@use './local'; @use '../tokens/colors'; h1 { color: colors.$ink; margin: local.$gap; }",
        )?;
        p.write(&format!("{root}/nested/_local.scss"), "$gap: 3px;")?;
        p.write(
            &format!("{root}/tokens/_colors.scss"),
            format!("$ink: {color};"),
        )?;
    }
    p.check(KIT, None)?;
    for (file, color) in [
        ("assets/libraries/kit/nested/theme.css", "red"),
        ("assets/custom.css", "blue"),
    ] {
        let css = fs::read_to_string(p.output(file))?;
        assert!(css.contains(color) && css.contains("3px"), "{css}");
    }
    for (root, other) in [("site", "kit"), ("kit", "site")] {
        let path = format!("{root}/nested/theme.scss");
        p.write(&path, format!("@use '../../{other}/tokens/colors';"))?;
        p.check(KIT, Some("scss_compile"))?;
        p.write(&path, "body { margin: 0; }")?;
    }
    Ok(())
}

#[test]
fn fixed_project_ceiling_never_suggests_a_larger_override() -> std::io::Result<()> {
    let p = Project::new()?;
    let maximum = regen_core::CommonContract::V2.max_limits().units;
    p.project(json!({"limits":{"units":maximum + 1}}))?;
    for options in [
        KIT,
        &[
            "--library",
            "kit=kit",
            "--limit",
            "units=18446744073709551615",
        ],
    ] {
        let result = p.run(options)?;
        let text = String::from_utf8_lossy(&result.stdout);
        assert_eq!(result.status.code(), Some(5), "{text}");
        assert!(result.stderr.is_empty());
        assert!(
            text.contains("units outside") && text.contains(&maximum.to_string()),
            "{text}"
        );
        assert!(
            !text.contains("raise limits.") && !text.contains("--limit"),
            "{text}"
        );
        assert_eq!(
            text.matches("https://regen.critx.ai/guide/workload-size/")
                .count(),
            1
        );
    }
    assert!(!p.output("index.html").exists());
    p.check(
        &[
            "--library",
            "kit=kit",
            "--limit",
            &format!("units={maximum}"),
        ],
        None,
    )?;
    Ok(())
}

#[test]
fn component_budget_names_the_active_limit() -> std::io::Result<()> {
    let p = Project::new()?;
    p.write("kit/base.css", vec![b' '; 131072])?;
    let message = p.check(
        &["--library", "kit=kit", "--limit", "memory_bytes=1048576"],
        Some("--limit memory_bytes="),
    )?;
    assert!(message.contains("library:kit/base.css"), "{message}");
    assert_eq!(
        message
            .matches("https://regen.critx.ai/guide/workload-size/")
            .count(),
        1
    );
    Ok(())
}

#[test]
fn document_import_uses_tracked_library_without_assets() -> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    fs::rename(p.0.join("kit"), p.0.join("site/kit"))?;
    p.project(json!({"kind":"document","config":null,"input":"shared.json","template":"page.html","libraries":{"kit":"kit"}}))?;
    p.write("site/page.html",r#"<!doctype html><html><head><title>Report</title></head><body>{% include "kit/panel.html" %}</body></html>"#)?;
    p.check(&[], None)?;
    assert!(!p.output("assets").exists());
    assert!(fs::read_to_string(p.output("index.html"))?.contains("Library heading"));
    Ok(())
}
#[cfg(feature = "documentation")]
#[test]
fn guide_shell_retains_named_tasks_tables_and_authored_order()
-> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    p.project(
        json!({"kind":"guide","template":"text.tera","shell":"kit","limits":{"markdown_bytes":12}}),
    )?;
    p.write("site/text.tera", "Plain edition")?;
    p.write("site/site.json",json!({"format":"regen.guide-selection/1","missing_links":"placeholder","use_components":["kit/base"],"minify":{"css":true},"asset_addresses":"content","pages":[{"source":"one.md","title":"First chapter","slug":"","id":"z"},{"source":"two.md","title":"Another chapter","slug":"next","id":"a"}],"supplementary_roots":[],"excluded_components":[]}).to_string())?;
    p.write("site/one.md","# Guide\n\n- [x] Read this\n\n| Part | Price |\n| --- | --- |\n| One | 1 |\n\n| Part | Price |\n| --- | --- |\n| Two | 2 |\n")?;
    p.write("site/two.md", "# Next\n")?;
    p.write("kit/panel.html",r#"<!doctype html><html><head><title>{{ page.title }}</title>{% for href in library_stylesheets %}<link rel="stylesheet" href="{{ href }}">{% endfor %}</head><body><nav>{% for row in navigation %}{{ row.title }}{% endfor %}</nav><main class="kit">{{ page.data.body | safe }}</main></body></html>"#)?;
    p.check(KIT, Some("limits.markdown_bytes"))?;
    let mut baseline = None;
    for level in ["none", "summary", "complete"] {
        if level == "complete" && !cfg!(feature = "evidence-zip") {
            continue;
        }
        p.check(
            &[
                "--library",
                "kit=kit",
                "--limit",
                "markdown_bytes=1024",
                "--evidence",
                level,
            ],
            None,
        )?;
        let notice = fs::read_to_string(p.output("footer-notices/notices/index.html"))?;
        assert!(
            notice.contains(r#"<pre class="verbatim-file-box"><code>Original terms</code></pre>"#)
        );
        assert!(notice.contains("libraries/kit/notices/NOTICE.txt"));
        assert!(notice.contains("<code>kit/NOTICE.txt</code>"));
        if let Some(expected) = &baseline {
            assert_eq!(&notice, expected, "notice changed with --evidence {level}");
        } else {
            baseline = Some(notice);
        }
    }
    let html = fs::read_to_string(p.output("index.html"))?;
    let group = fs::read_dir(p.output("assets"))?
        .filter_map(Result::ok)
        .find(|entry| entry.file_name().len() == 64)
        .ok_or("guide asset address")?;
    let css = fs::read_to_string(group.path().join("libraries/kit/base.css"))?;
    assert!(css.contains("margin:0"), "{css}");
    for term in [
        "class=\"kit\"",
        "base.css",
        "aria-label=\"Read this\"",
        "Reference table: Guide\"",
        "Reference table: Guide (2)",
    ] {
        assert!(html.contains(term), "{html}");
    }
    assert!(html.contains("<nav>First chapterAnother chapter"), "{html}");
    Ok(())
}
#[cfg(feature = "documentation")]
#[test]
fn guide_footer_notices_follow_the_shell_when_importing_terminess() -> std::io::Result<()> {
    let p = Project::new()?;
    let mut project =
        json!({"kind":"guide","template":"text.tera","libraries":{"kit":null,"regen-docs":null}});
    p.write("site/text.tera", "Plain edition")?;
    p.write("site/one.md", "# Guide\n")?;
    p.write(
        "site/site.json",
        json!({
            "format":"regen.guide-selection/1","use_components":["regen-docs/terminess"],
            "pages":[{"source":"one.md","title":"Guide","slug":"","id":"guide"}],
            "supplementary_roots":[],"excluded_components":[]
        })
        .to_string(),
    )?;
    let libraries = &[
        "--library",
        "kit=kit",
        "--library",
        concat!(
            "regen-docs=",
            env!("CARGO_MANIFEST_DIR"),
            "/../../libraries/regen-docs"
        ),
    ];
    p.project(project.clone())?;
    p.check(libraries, None)?;
    assert!(!p.output("footer-notices").exists());

    project["shell"] = json!("kit");
    p.project(project)?;
    p.write("kit/panel.html", r#"<!doctype html><html><head><title>{{ page.title }}</title></head><body>{{ page.data.body | safe }}</body></html>"#)?;
    p.check(libraries, None)?;
    assert_eq!(fs::read_dir(p.output("footer-notices"))?.count(), 1);
    let notice = fs::read_to_string(p.output("footer-notices/notices/index.html"))?;
    assert!(notice.contains("Original terms") && notice.contains("kit/NOTICE.txt"));
    Ok(())
}
#[cfg(feature = "watch-http")]
#[test]
fn preview_resolves_external_slots_and_honors_limits() -> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    p.project(json!({"limits":{"max_resources":1}}))?;
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&p.0)
        .args([
            "preview",
            "--root",
            "site",
            "--libraries-root",
            ".",
            "--library",
            "kit=kit",
            "--limit",
            "max_resources=40",
            "--ticks",
            "1",
        ])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let html = fs::read_to_string(p.output("current/index.html"))?;
    assert!(html.contains("Library heading") && html.contains("base.css"));
    Ok(())
}
#[cfg(feature = "evidence-zip")]
#[test]
fn complete_record_with_custom_limits_keeps_the_logical_inputs()
-> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    let message = p.check(
        &[
            "--library",
            "kit=kit",
            "--limit",
            "units=1100000",
            "--evidence",
            "complete",
        ],
        None,
    )?;
    assert!(message.contains("regen-evidence.zip"));
    assert!(
        p.0.join("site/.regen/runs/out/regen-evidence.zip")
            .is_file()
    );
    Ok(())
}
#[test]
fn image_data_is_inert() -> std::io::Result<()> {
    let p = Project::new()?;
    for (image, accepted) in [
        (
            "data:image/svg+xml,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%3E%3C%2Fsvg%3E",
            true,
        ),
        (
            "data:image/svg+xml,%3Csvg%3E%3Cscript%3Ealert(1)%3C%2Fscript%3E%3C%2Fsvg%3E",
            false,
        ),
    ] {
        p.write("site/page.html",format!("<!doctype html><html><head><title>Images</title></head><body><img alt=\"sample\" src=\"{image}\"></body></html>"))?;
        let output = p.run(KIT)?;
        assert_eq!(
            output.status.success(),
            accepted,
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
    Ok(())
}
impl Project {
    fn add_model(&self) -> std::io::Result<()> {
        let mut c = Project::components();
        c["panel"]["state_models"] = json!([{"name":"counter","wasm":"counter.wasm","model":"model.json","numeric_policy":"numeric.json","schemas":{"state":"state.json","projection":"projection.json","snapshot":"snapshot.json","command":"command.json"},"initial_state":"initial.json","capacity_profile":"regen.model-capacity.bounded/1"}]);
        self.library(c)?;
        use regen_state::example;
        for (name, data) in [
            ("model", example::MODEL),
            ("numeric", example::NUMERIC),
            ("state", example::STATE_SCHEMA),
            ("command", example::COMMAND_SCHEMA),
            ("projection", example::PROJECTION_SCHEMA),
            ("snapshot", example::SNAPSHOT_SCHEMA),
        ] {
            self.write(&format!("kit/{name}.json"), data)?;
        }
        self.write("kit/initial.json",r#"{"revision":0,"model_revision":0,"channel_revisions":[0,0],"channels":[2,1],"title":"Study"}"#)?;
        Ok(())
    }
}

#[test]
fn malformed_component_modules_leave_the_last_build_in_place() -> std::io::Result<()> {
    let p = Project::new()?;
    p.check(KIT, None)?;
    let page = p.output("index.html");
    let installed = fs::read(&page)?;
    p.add_model()?;
    for module in [
        &b"not wasm"[..],
        b"\0asm\x01\0\0\0\x02\x01\x01",             // imports
        b"\0asm\x01\0\0\0\x05\x04\x01\x01\x10\x11", // wrong memory ceiling
        b"\0asm\x01\0\0\0\x07\x02\x05\x08",         // truncated export name
        b"\0asm\x01\0\0\0\x07\xff\xff\xff\xff\x10", // section length overflows u32
        b"\0asm\x01\0\0\0\x02\x02\x00\x01",         // trailing bytes
        b"\0asm\x01\0\0\0\x0a\x01\x04",             // missing memory and exports
    ] {
        p.write("kit/counter.wasm", module)?;
        p.check(KIT, Some("component_model"))?;
        assert_eq!(fs::read(&page)?, installed);
    }
    Ok(())
}

#[test]
#[ignore = "requires the compiled wasm32-unknown-unknown regen-state module in REGEN_COMPONENT_WASM and Node"]
fn wasm_component_projects_edits_and_rejects_tampering() -> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    p.add_model()?;
    p.write(
        "kit/counter.wasm",
        fs::read(std::env::var_os("REGEN_COMPONENT_WASM").ok_or("REGEN_COMPONENT_WASM")?)?,
    )?;
    p.write("kit/panel.html",r#"<main data-regen-state="{{ libraries.kit.models.counter }}"><span data-regen-text="/sum">Static</span></main>"#)?;
    p.check(KIT, None)?;
    let html = fs::read_to_string(p.output("index.html"))?;
    assert!(html.contains("descriptor.json") && html.contains("component.mjs"));
    let output = Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/site_component.mjs"))
        .arg(p.output("assets/libraries"))
        .arg(p.0.join("profile"))
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    use regen_state::logo;
    for (name, data) in [
        ("model", logo::MODEL),
        ("numeric", logo::NUMERIC),
        ("state", logo::STATE_SCHEMA),
        ("command", logo::COMMAND_SCHEMA),
        ("projection", logo::PROJECTION_SCHEMA),
        ("snapshot", logo::SNAPSHOT_SCHEMA),
    ] {
        p.write(&format!("kit/{name}.json"), data)?;
    }
    p.write(
        "kit/initial.json",
        serde_json::to_vec(&logo::State::default())?,
    )?;
    let descriptor = p.output("assets/libraries/kit/models/counter/descriptor.json");
    let previous: Value = serde_json::from_slice(&fs::read(&descriptor)?)?;
    p.check(KIT, None)?;
    let current: Value = serde_json::from_slice(&fs::read(descriptor)?)?;
    let mut library: Value = serde_json::from_slice(&fs::read(p.0.join("kit/library.json"))?)?;
    library["components"]["panel"]["state_models"][0]["initial_snapshots"] = json!("book.json");
    p.write("kit/library.json", serde_json::to_vec(&library)?)?;
    p.write(
        "kit/book.json",
        json!({"model":current["identity"],"revision":0,"snapshots":[]}).to_string(),
    )?;
    p.check(KIT, None)?;
    p.write(
        "kit/book.json",
        json!({"model":previous["identity"],"revision":0,"snapshots":[]}).to_string(),
    )?;
    p.check(KIT, Some("model_mismatch"))?;
    p.write("kit/book.json", "{}")?;
    p.check(KIT, Some("missing field"))?;
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn ordered_steps_feed_a_site_without_writing_intermediates()
-> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    let mut config = Project::config();
    config["assets"] = json!([{"resource":"argument.svg","destination":"assets/argument.svg"}]);
    p.write("site/site.json", config.to_string())?;
    for (name, bytes) in [
        (
            "system",
            include_str!("../../../examples/diagrams/gsn/system.json"),
        ),
        (
            "sensor",
            include_str!("../../../examples/diagrams/gsn/sensor.json"),
        ),
        (
            "set",
            include_str!("../../../examples/diagrams/gsn/set.json"),
        ),
    ] {
        p.write(&format!("site/{name}.json"), bytes)?;
    }
    let gsn = json!({"kind":"gsn","input":"set.json","sources":{"system/case.json":"system.json","sensor/case.json":"sensor.json"},"output":"stage/book.json"});
    let svg = json!({"kind":"diagram","input":"stage/book.json","view":"sensor-v1","output":"stage/argument.svg"});
    p.project(json!({"resources":{"argument.svg":"stage/argument.svg"},"steps":[gsn,svg]}))?;
    p.check(
        &["--library", "kit=kit", "--verify", "--evidence", "summary"],
        None,
    )?;
    let figure = fs::read_to_string(p.output("assets/argument.svg"))?;
    assert!(figure.contains("<svg"));
    assert!(!p.0.join("site/stage").exists());
    for (bad, message) in [
        (
            json!({"kind":"diagram","input":"../bad","output":"a.svg"}),
            "portable project path",
        ),
        (
            json!({"kind":"diagram","input":"system.json","output":"page.json"}),
            "hide an existing path",
        ),
        (
            json!({"kind":"diagram","input":"stage/book.json","output":".regen/a.svg"}),
            "outside .regen",
        ),
        (
            json!({"kind":"exec","input":"site.json","output":"file"}),
            "step kind",
        ),
    ] {
        p.project(json!({"steps":[bad]}))?;
        p.check(KIT, Some(message))?;
        assert_eq!(fs::read_to_string(p.output("assets/argument.svg"))?, figure);
    }
    Ok(())
}

#[cfg(feature = "documentation")]
#[test]
fn guide_steps_and_groups_reach_the_reader() -> Result<(), Box<dyn std::error::Error>> {
    let p = Project::new()?;
    p.project(
        json!({"kind":"guide","template":"text.tera","libraries":{},"steps":[
            {"kind":"diagram","input":"checkout.json","output":"figures/checkout.svg"}
        ]}),
    )?;
    p.write(
        "site/checkout.json",
        include_str!("../../../examples/documentation/checkout.json"),
    )?;
    p.write("site/text.tera", "Plain edition")?;
    p.write(
        "site/one.md",
        "# Orders\n\n![Checkout](figures/checkout.svg)\n",
    )?;
    let mut selection = json!({"format":"regen.guide-selection/1","pages":[{"source":"one.md","title":"Orders","slug":"","id":"home"}],"supplementary_roots":[],"excluded_components":[],"groups":[{"id":"orders","label":"Order processing","pages":["home"]}]});
    p.write("site/site.json", selection.to_string())?;
    p.check(&["--evidence", "summary"], None)?;
    let html = fs::read_to_string(p.output("index.html"))?;
    assert!(
        html.contains("Order processing")
            && html.contains(r#"class="guide-svg-embed""#)
            && html.contains(r#"aria-label="Checkout""#)
    );
    assert!(!p.0.join("site/figures").exists());
    selection["groups"][0]["pages"] = json!(["absent"]);
    p.write("site/site.json", selection.to_string())?;
    p.check(&[], Some("selected page IDs"))?;
    Ok(())
}
