// SPDX-License-Identifier: Apache-2.0
//! `regen site` end to end: a plain-text page beside the HTML pages, page data
//! in TOML and shared data in YAML, built twice to the same bytes.
#![cfg(all(feature = "site", feature = "toml", feature = "yaml"))]
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-cli-site-formats-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    fn site(&self, output: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .args(["site", "--root"])
            .arg(&self.0)
            .args([
                "--config",
                "project/site.json",
                "--output",
                output,
                "--json",
            ])
            .output()
            .unwrap()
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
#[path = "support/portable.rs"]
mod portable;

fn snapshot(path: &Path) -> BTreeMap<String, Vec<u8>> {
    fn visit(root: &Path, path: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                visit(root, &entry.path(), files);
            } else {
                let name = portable::relative_name(entry.path().strip_prefix(root).unwrap());
                files.insert(name, fs::read(entry.path()).unwrap());
            }
        }
    }
    let mut files = BTreeMap::new();
    visit(path, path, &mut files);
    files
}

#[cfg(feature = "documentation")]
#[test]
fn guide_reads_one_record_for_both_editions_and_protects_chapters()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let project = |output| {
        json!({"format":"regen.project/1","kind":"guide","config":"pages.json",
        "input":null,"resources":{"data":"data.json"},"template":"agents.txt","output":output})
    };
    dir.write(
        "regen.project.json",
        &serde_json::to_vec(&project("out")).unwrap(),
    );
    dir.write("pages.json", &serde_json::to_vec(&json!({"format":"regen.guide-selection/1",
        "title":"Reading","pages":[{"source":"chapters/home.md","title":"Home","slug":"","id":"home"},
        {"source":"chapters/record.md","title":"Record","slug":"record","id":"record"}],
        "supplementary_roots":[],"excluded_components":[],
        "includes":{"record":{"template":"record.md.tera","data":"data.json"}}})).unwrap());
    dir.write("chapters/home.md", b"# Home\n");
    dir.write(
        "chapters/record.md",
        b"# Record\n\n```regen-include\nrecord\n```\n",
    );
    dir.write("record.md.tera", b"### {{ data.value }}\n");
    dir.write("agents.txt", b"{{ shared.data.value }}\n");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&dir.0)
            .args(["run", "--root", "."])
            .output()
            .unwrap()
    };
    let build = || {
        let result = run();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    for value in ["Original entry", "Edited entry"] {
        dir.write(
            "data.json",
            &serde_json::to_vec(&json!({"value":value})).unwrap(),
        );
        build();
        let html = fs::read_to_string(dir.0.join("out/record/index.html")).unwrap();
        assert!(html.contains(value));
        assert_eq!(
            fs::read_to_string(dir.0.join("out/agents/all.txt"))
                .unwrap()
                .trim(),
            value
        );
    }
    let before = snapshot(&dir.0.join("out"));
    assert!(before.keys().all(|p| !p.ends_with(".woff2")
        && !p.ends_with("/r1.svg")
        && !p.contains("regen-diagram.")));
    build();
    assert_eq!(snapshot(&dir.0.join("out")), before);
    assert!(!dir.0.join(".regen/runs/out").exists());
    for level in ["summary", "complete"] {
        if level == "complete" && !cfg!(feature = "evidence-zip") {
            continue;
        }
        let run = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&dir.0)
            .args(["run", "--evidence", level, "--json"])
            .output()?;
        let result = success(&run);
        assert_eq!(
            result.pointer("/evidence/level").and_then(Value::as_str),
            Some(level)
        );
        assert_eq!(snapshot(&dir.0.join("out")), before);
        assert!(
            dir.0
                .join(
                    result
                        .pointer("/evidence/companion")
                        .and_then(Value::as_str)
                        .ok_or("no guide companion")?
                )
                .is_file()
        );
    }

    let diagram = include_str!("../../../examples/diagrams/graph/architecture.json");
    let fence = format!("```regen-diagram\n{diagram}\n```\n");
    dir.write(
        "chapters/record.md",
        format!("# Record\n\n{fence}\n```regen-include\nrecord\n```\n\n{fence}").as_bytes(),
    );
    build();
    let html = fs::read_to_string(dir.0.join("out/record/index.html")).unwrap();
    for level in [2, 4] {
        assert!(html.contains(&format!("<h{level} tabindex=\"-1\"")));
        assert!(html.contains(&format!("<h{}>Components and details", level + 1)));
    }
    dir.write(
        "regen.project.json",
        &serde_json::to_vec(&project("chapters")).unwrap(),
    );
    let sources = snapshot(&dir.0);
    let refusal = run();
    assert!(!refusal.status.success());
    assert!(String::from_utf8_lossy(&refusal.stderr).contains("input_output_overlap"));
    assert_eq!(snapshot(&dir.0), sources);
    Ok(())
}

#[cfg(feature = "documentation")]
#[test]
fn guide_placeholders_keep_labels_and_disappear_as_files_return()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    dir.write("regen.project.json", br#"{"format":"regen.project/1","kind":"guide","config":"pages.json","resources":{},"input":null,"template":"text.tera","output":"out"}"#);
    dir.write("text.tera", b"Workshop notes\n");
    dir.write("index.md", b"# Workshop\n\n[Plans](plan.md)\n");
    let markdown = b"# Plans\n\n![Side view](img/side.jpg)\n[Parts](kit.pdf#nuts&bolts) and [again](kit.pdf#nuts&bolts)\n\n[Workshop](index.md) and [list](list.txt)\n";
    dir.write("list.txt", b"Parts list\n");
    dir.write("plan.md", markdown);
    let selection = |policy: Option<&str>| -> Result<(), Box<dyn std::error::Error>> {
        let mut pages = json!({"format":"regen.guide-selection/1","pages":[
            {"source":"index.md","slug":"","title":"Workshop","id":"home"},
            {"source":"plan.md","slug":"plans","title":"Plans","id":"plans"}],
            "supplementary_roots":[],"excluded_components":[]});
        if let Some(value) = policy {
            pages
                .as_object_mut()
                .ok_or("guide selection")?
                .insert("missing_links".into(), json!(value));
        }
        dir.write("pages.json", &serde_json::to_vec(&pages)?);
        Ok(())
    };
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&dir.0)
            .args(["run", "--root", "."])
            .args(extra)
            .output()
    };
    let out = dir.0.join("out");
    for policy in [None, Some("refuse")] {
        selection(policy)?;
        let strict = run(&["--json"])?;
        assert_eq!(strict.status.code(), Some(2));
        let error: Value = serde_json::from_slice(&strict.stdout)?;
        assert_eq!(
            error.pointer("/diagnostics/0/code"),
            Some(&json!("docs_link"))
        );
        assert_eq!(
            error.pointer("/diagnostics/0/phase"),
            Some(&json!("admission"))
        );
        assert_eq!(
            error.pointer("/next/selection/missing_links"),
            Some(&json!("placeholder"))
        );
        assert!(!out.exists());
    }
    selection(Some("placeholder"))?;
    let result = run(&[])?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        result.stdout,
        b"Installed incomplete guide: 3 unresolved references to 2 targets.\n"
    );
    let report = success(&run(&["--json"])?);
    let warnings = report
        .pointer("/guide/warnings")
        .and_then(Value::as_array)
        .ok_or("no warnings")?;
    assert_eq!(
        warnings
            .iter()
            .map(|r| json!([r["source"], r["line"], r["url"], r["kind"]]))
            .collect::<Vec<_>>(),
        [
            json!(["plan.md", 3, "img/side.jpg", "image"]),
            json!(["plan.md", 4, "kit.pdf#nuts&bolts", "attachment"]),
            json!(["plan.md", 4, "kit.pdf#nuts&bolts", "attachment"])
        ]
    );
    let html = fs::read_to_string(out.join("plans/index.html"))?;
    assert!(html.contains("Side view</em>") && html.contains("[Missing image: img/side.jpg]"));
    assert!(
        html.contains("Parts</em>")
            && html.contains("again</em>")
            && html
                .matches("[Missing attachment: kit.pdf#nuts&amp;bolts]")
                .count()
                == 2
    );
    assert!(
        html.contains("href=\"../index.html\"")
            && html.contains("href=\"../assets/source/list.txt.txt\"")
    );
    assert!(!html.contains("<img") && !html.contains("href=\"kit.pdf"));
    for path in ["plans/index.html", "index.html", "agents/all.txt"] {
        assert!(fs::read_to_string(out.join(path))?.contains("Incomplete guide:"));
    }
    let installed = snapshot(&out);
    assert!(
        installed
            .keys()
            .all(|p| !p.ends_with(".jpg") && !p.ends_with(".pdf"))
    );
    selection(None)?;
    assert_eq!(run(&[])?.status.code(), Some(2));
    assert_eq!(snapshot(&out), installed);
    selection(Some("placeholder"))?;
    for bad in ["../escape.pdf", "bad%20name.pdf"] {
        dir.write("plan.md", format!("[Parts]({bad})").as_bytes());
        let error = run(&["--json"])?;
        assert_eq!(error.status.code(), Some(2));
        assert!(!String::from_utf8_lossy(&error.stdout).contains("placeholder"));
    }
    #[cfg(unix)]
    {
        fs::create_dir(dir.0.join("real"))?;
        std::os::unix::fs::symlink("real", dir.0.join("alias"))?;
        dir.write("plan.md", b"![Side](alias/absent.jpg)");
        let error = run(&["--json"])?;
        assert_eq!(error.status.code(), Some(2));
        assert!(!String::from_utf8_lossy(&error.stdout).contains("placeholder"));
        selection(None)?;
        let strict = run(&["--json"])?;
        assert_eq!(strict.status.code(), Some(2));
        let error: Value = serde_json::from_slice(&strict.stdout)?;
        assert_eq!(
            error.pointer("/diagnostics/0/code"),
            Some(&json!("docs_link"))
        );
        assert_eq!(
            error.pointer("/diagnostics/0/phase"),
            Some(&json!("admission"))
        );
        assert!(error.get("next").is_none());
        assert!(strict.stderr.is_empty());
        assert!(
            error
                .pointer("/diagnostics/0/message")
                .and_then(Value::as_str)
                .is_some_and(|s| s.contains(
                    "plan.md:1: unresolved link `alias/absent.jpg`; link to the source file"
                ))
        );
        fs::create_dir(dir.0.join("real/sub"))?;
        dir.write("plan.md", b"![Side](alias/sub)");
        success(&run(&["--json"])?);
        assert!(
            fs::read_to_string(out.join("plans/index.html"))?
                .contains(r#"<img src="../assets/source-directory.txt" alt="Side" />"#)
        );
        selection(Some("placeholder"))?;
        assert_eq!(run(&[])?.status.code(), Some(2));
        // Restore the installed incomplete guide for the failed-build checks below.
        dir.write("plan.md", markdown);
        success(&run(&["--json"])?);
        use std::os::unix::fs::PermissionsExt;
        dir.write("private/file.pdf", b"Private");
        let private = dir.0.join("private");
        let permissions = fs::metadata(&private)?.permissions();
        fs::set_permissions(&private, fs::Permissions::from_mode(0o000))?;
        if fs::metadata(private.join("file.pdf")).is_err() {
            dir.write("plan.md", b"[Parts](private/file.pdf)");
            let error = run(&["--json"])?;
            assert!(!error.status.success());
            assert!(!String::from_utf8_lossy(&error.stdout).contains("placeholder"));
        }
        fs::set_permissions(private, permissions)?;
    }
    dir.write("plan.md", b"```regen-include\nunknown\n```\n");
    assert!(!run(&[])?.status.success());
    fs::remove_file(dir.0.join("plan.md"))?;
    assert!(!run(&[])?.status.success());
    assert_eq!(snapshot(&out), installed);
    dir.write("plan.md", markdown);
    dir.write("kit.pdf", &vec![0; 1024 * 1024 + 1]);
    let limited = run(&["--capacity", "bounded", "--json"])?;
    assert_eq!(limited.status.code(), Some(5));
    assert_eq!(snapshot(&out), installed);
    dir.write("kit.pdf", b"Parts");
    assert_eq!(
        run(&[])?.stdout,
        b"Installed incomplete guide: 1 unresolved reference to 1 target.\n"
    );
    let partial = success(&run(&["--json"])?);
    assert_eq!(
        partial.pointer("/guide/unresolved_references"),
        Some(&json!(1))
    );
    assert_eq!(
        partial.pointer("/guide/unresolved_targets"),
        Some(&json!(1))
    );
    assert_eq!(fs::read(out.join("assets/source/kit.pdf"))?, b"Parts");
    dir.write("img/side.jpg", b"Side");
    assert_eq!(
        success(&run(&["--json"])?).pointer("/guide/warnings"),
        Some(&json!([]))
    );
    for path in ["plans/index.html", "index.html", "agents/all.txt"] {
        assert!(!fs::read_to_string(out.join(path))?.contains("Incomplete guide:"));
    }
    selection(None)?;
    success(&run(&["--json"])?);
    let default = snapshot(&out);
    selection(Some("refuse"))?;
    success(&run(&["--json"])?);
    assert_eq!(snapshot(&out), default);
    for policy in [None, Some("placeholder")] {
        selection(policy)?;
        for (target, wanted, actual) in [
            ("Kit.pdf", "Kit.pdf", "kit.pdf"),
            ("Img/side.jpg", "Img", "img"),
            ("Img/absent.jpg", "Img", "img"),
        ] {
            dir.write("plan.md", format!("[Parts]({target})").as_bytes());
            let result = run(&["--json"])?;
            assert_eq!(result.status.code(), Some(2));
            let error: Value = serde_json::from_slice(&result.stdout)?;
            assert_eq!(
                error.pointer("/diagnostics/0/code"),
                Some(&json!("docs_link"))
            );
            assert!(result.stderr.is_empty());
            let text = error
                .pointer("/diagnostics/0/message")
                .and_then(Value::as_str)
                .ok_or("missing cause")?;
            assert!(text.contains(&format!("`{wanted}` exists as `{actual}`")));
            assert!(!text.contains("placeholder") && error.get("next").is_none());
        }
    }
    dir.write("plan.md", b"[Reference][ref]\n\n[ref]: sheet.pdf\n\n[![Side](side.jpg)](plan.pdf)\n\n[<b>Label</b>](sheet.pdf#<i>)");
    success(&run(&["--json"])?);
    let html = fs::read_to_string(out.join("plans/index.html"))?;
    for expected in [
        r#"<em>Reference</em> <span data-regen-missing="sheet.pdf">[Missing attachment: sheet.pdf]</span>"#,
        r#"<em><em>Side</em> <span data-regen-missing="side.jpg">[Missing image: side.jpg]</span></em> <span data-regen-missing="plan.pdf">[Missing attachment: plan.pdf]</span>"#,
        r#"<em>&lt;b&gt;Label&lt;/b&gt;</em> <span data-regen-missing="sheet.pdf#&lt;i&gt;">[Missing attachment: sheet.pdf#&lt;i&gt;]</span>"#,
    ] {
        assert!(html.contains(expected), "{expected}");
    }
    let mut pages: Value = serde_json::from_slice(&fs::read(dir.0.join("pages.json"))?)?;
    pages.as_object_mut().ok_or("guide selection")?.insert(
        "includes".into(),
        json!({"parts":{"source":"absent-fragment.md"}}),
    );
    dir.write("pages.json", &serde_json::to_vec(&pages)?);
    dir.write("plan.md", b"```regen-include\nparts\n```\n");
    let result = run(&["--json"])?;
    assert_eq!(result.status.code(), Some(7));
    let error: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(
        error.pointer("/diagnostics/0/code"),
        Some(&json!("host_io"))
    );
    assert!(error.get("next").is_none());
    assert!(result.stderr.is_empty());
    assert!(!std::str::from_utf8(&result.stdout)?.contains("placeholder"));
    Ok(())
}

const HOME: &[u8] = b"title = \"Rules\"\ndescription = \"Rules from TOML\"\n\n[[data.rules]]\nid = \"CX-1\"\ntext = \"Keep <it> & simple\"\n\n[[data.rules]]\nid = \"CX-2\"\ntext = \"Bind every byte\"\n";
const PAGE: &[u8] = b"<!doctype html><html lang=\"{{ language.code }}\"><head><meta charset=\"utf-8\"><title>{{ page.title }}</title></head><body><h1>{{ shared.heading }}</h1><ul>{% for rule in page.data.rules %}<li>{{ rule.id }}: {{ rule.text }}</li>{% endfor %}</ul>{% for item in navigation %}{% if item.media_type != \"text/html\" %}<a href=\"{{ item.path }}\">{{ item.title }}</a>{% endif %}{% endfor %}</body></html>";
const AGENTS: &[u8] = b"# {{ shared.heading }}\n{% for rule in page.data.rules %}\n## {{ rule.id }}\n{{ rule.text }}\n{% endfor %}";
fn project() -> Directory {
    let directory = Directory::new();
    let config = json!({"format":"regen.site-config/1","site_id":"formats",
        "site":{"title":"Formats","base_url":"https://example.org/formats/","default_language":"en"},
        "languages":[{"code":"en","name":"English","direction":"ltr","data":"language.json"}],
        "pages":[{"translation_id":"home","language":"en","slug":"","template":"page.html","data":"home.toml"},
            {"translation_id":"agents","language":"en","slug":"agents","file":"all.txt","template":"agents.txt.tera","data":"agents.data"}],
        "shared":"shared.yaml","assets":[],"mode":"offline","adapted_origins":[],
        "data_formats":{"agents.data":"toml"}});
    directory.write("project/site.json", &serde_json::to_vec(&config).unwrap());
    directory.write("project/language.json", b"{}");
    directory.write("project/shared.yaml", b"heading: Guidelines & rules\n");
    directory.write("project/home.toml", HOME);
    directory.write(
        "project/agents.data",
        &[
            b"title = \"Agents\"\ndescription = \"\"\n".as_slice(),
            &HOME[HOME.iter().position(|b| *b == b'[').unwrap()..],
        ]
        .concat(),
    );
    directory.write("project/page.html", PAGE);
    directory.write("project/agents.txt.tera", AGENTS);
    directory
}
#[test]
fn site_writes_a_text_page_and_reads_toml_and_yaml_data_deterministically()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = project();
    let first = success(&directory.site("out"));
    let agents = fs::read_to_string(directory.0.join("out/agents/all.txt")).unwrap();
    // Written as the template renders it: no HTML escaping, no appended binding comment.
    assert_eq!(
        agents,
        "# Guidelines & rules\n\n## CX-1\nKeep <it> & simple\n\n## CX-2\nBind every byte\n"
    );
    let home = fs::read_to_string(directory.0.join("out/index.html")).unwrap();
    assert!(home.contains("<h1>Guidelines &amp; rules</h1>"), "{home}");
    assert!(
        home.contains("<li>CX-1: Keep &lt;it&gt; &amp; simple</li>"),
        "{home}"
    );
    assert!(
        home.contains("<a href=\"agents&#x2F;all.txt\">Agents</a>"),
        "{home}"
    );
    let rows = first
        .get("inventory")
        .and_then(Value::as_array)
        .ok_or("missing inventory")?;
    assert!(
        rows.iter()
            .any(|r| r["path"] == "agents/all.txt" && r["media_type"] == "text/plain")
    );
    #[cfg(feature = "evidence-zip")]
    {
        let result = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&directory.0)
            .args([
                "site",
                "--config",
                "project/site.json",
                "--output",
                "out",
                "--evidence",
                "complete",
            ])
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let member = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&directory.0)
            .args([
                "evidence",
                "read",
                ".regen/runs/out/regen-evidence.zip",
                "regen-site.json",
            ])
            .output()?;
        let site = success(&member);
        let payloads = site
            .get("payloads")
            .and_then(Value::as_array)
            .ok_or("missing payloads")?;
        let payload = |path: &str| {
            payloads
                .iter()
                .find(|p| p.get("destination").and_then(Value::as_str) == Some(path))
                .ok_or("missing payload")
        };
        assert_eq!(
            payload("agents/all.txt")?
                .pointer("/artifact/media_type")
                .and_then(Value::as_str)
                .ok_or("missing media type")?,
            "text/plain"
        );
        assert_eq!(
            payload("index.html")?
                .pointer("/artifact/media_type")
                .and_then(Value::as_str),
            Some("text/html")
        );
        let route = site
            .get("routes")
            .and_then(Value::as_array)
            .ok_or("missing routes")?
            .iter()
            .find(|r| r.get("translation_id").and_then(Value::as_str) == Some("agents"))
            .ok_or("missing agents route")?;
        assert_eq!(
            (route["route"].as_str(), route["media_type"].as_str()),
            (Some("/agents/all.txt"), Some("text/plain"))
        );
        let resources = site
            .get("resources")
            .and_then(Value::as_array)
            .ok_or("missing resources")?;
        let resource = |name: &str| {
            resources
                .iter()
                .find(|r| r.get("logical_name").and_then(Value::as_str) == Some(name))
                .ok_or("missing resource")
        };
        assert_eq!(
            resource("home.toml")?
                .pointer("/artifact/media_type")
                .and_then(Value::as_str)
                .ok_or("missing TOML media type")?,
            "application/toml"
        );
        assert_eq!(
            resource("home.toml")?
                .pointer("/artifact/sha256")
                .and_then(Value::as_str)
                .ok_or("missing TOML digest")?,
            regen_core::sha256(HOME)
        );
        assert_eq!(
            resource("shared.yaml")?
                .pointer("/artifact/profile/id")
                .and_then(Value::as_str)
                .ok_or("missing YAML profile")?,
            "yaml12-core-single-string-keys"
        );
        assert_eq!(
            resource("agents.data")?
                .pointer("/artifact/profile/id")
                .and_then(Value::as_str)
                .ok_or("missing data profile")?,
            "toml11"
        );
    }
    // Built again, here and in a fresh directory: the same bytes.
    let before = snapshot(&directory.0.join("out"));
    success(&directory.site("out"));
    assert_eq!(snapshot(&directory.0.join("out")), before);
    let fresh = project();
    success(&fresh.site("out"));
    assert_eq!(snapshot(&fresh.0.join("out")), before);
    Ok(())
}
#[test]
fn a_toml_syntax_error_names_the_data_file() {
    let directory = project();
    directory.write("project/home.toml", b"title = \n");
    let output = directory.site("out");
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("toml_syntax") && text.contains("home.toml (toml)"),
        "{text}"
    );
}
