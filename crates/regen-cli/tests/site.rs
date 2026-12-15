// SPDX-License-Identifier: Apache-2.0
use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-cli-site-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .arg(args[0])
            .arg("--root")
            .arg(&self.0)
            .args(&args[1..])
            .arg("--json")
            .output()
            .unwrap()
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{error}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}
#[test]
fn site_capability_is_explicit_and_descriptor_bytes_are_observed() {
    let directory = Directory::new();
    fs::copy(env!("CARGO_BIN_EXE_regen"), directory.0.join("package.bin")).unwrap();
    let output = directory.run(&["site-descriptor", "--package", "package.bin"]);
    #[cfg(feature = "site")]
    {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result = json(&output);
        assert_eq!(result["descriptor"]["id"], "regen-site");
        assert_eq!(result["qualification"], "not_run");
        let schema = result["config_schema_utf8"].as_str().unwrap().as_bytes();
        assert_eq!(
            result["descriptor"]["operations"][0]["config_schema"]["sha256"],
            regen_core::sha256(schema)
        );
        assert_eq!(schema, regen_render::site::CONFIG_SCHEMA);
        let exact = result["descriptor_utf8"].as_str().unwrap();
        assert_eq!(
            result["descriptor_sha256"],
            regen_core::sha256(exact.as_bytes())
        );
        let decoded: Value = serde_json::from_str(exact).unwrap();
        assert_eq!(decoded, result["descriptor"]);
    }
    #[cfg(not(feature = "site"))]
    {
        assert!(!output.status.success());
        assert_eq!(json(&output)["diagnostics"][0]["code"], "site_unavailable");
    }
}
#[test]
fn incomplete_site_requests_never_replace_current_output() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("site")).unwrap();
    fs::write(directory.0.join("site/index.html"), b"last good generation").unwrap();
    let output = directory.run(&[
        "site-build",
        "--output",
        "site",
        "--request",
        "invalid-site",
    ]);
    assert!(!output.status.success());
    assert_eq!(
        fs::read(directory.0.join("site/index.html")).unwrap(),
        b"last good generation"
    );
    #[cfg(not(feature = "site"))]
    assert_eq!(json(&output)["diagnostics"][0]["code"], "site_unavailable");
}

#[cfg(not(all(feature = "site", feature = "evidence-zip")))]
#[test]
fn configured_editor_requires_the_site_and_archive_readers() {
    let output = Directory::new().run(&[
        "editor-session",
        "--config",
        "site.json",
        "--report-root",
        "public",
        "--report",
        "regen-site.json",
    ]);
    assert_eq!(output.status.code(), Some(3));
    assert!(
        json(&output)
            .pointer("/diagnostics/0/message")
            .and_then(Value::as_str)
            .is_some_and(|message| message.contains("site,evidence-zip"))
    );
}
#[cfg(not(feature = "site"))]
#[test]
fn first_use_site_commands_are_unavailable_before_source_capture() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("out")).unwrap();
    fs::write(directory.0.join("out/last-good"), b"keep").unwrap();
    for args in [
        vec![
            "render",
            "--input",
            "absent.json",
            "--template",
            "absent.html",
            "--output",
            "out",
        ],
        vec!["site", "--config", "absent.json", "--output", "out"],
    ] {
        let output = directory.run(&args);
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(json(&output)["diagnostics"][0]["code"], "site_unavailable");
        assert_eq!(json(&output)["installation"], "not_attempted");
        assert_eq!(
            fs::read(directory.0.join("out/last-good")).unwrap(),
            b"keep"
        );
    }
}

#[cfg(feature = "site")]
#[path = "support/portable.rs"]
mod portable;

#[cfg(feature = "site")]
mod first_use {
    use super::*;
    use regen_core::{ArtifactStorage, sha256};
    use serde_json::json;
    use std::{collections::BTreeMap, path::Path};

    const DATA: &[u8] = br#"{"title":"An <exact> page","description":"","data":{"message":"<script>&","number":9007199254740993}}"#;
    const TEMPLATE: &[u8] = br#"<!doctype html><html lang="{{ language.code }}"><head><meta charset="utf-8"><title>{{ page.title }}</title></head><body><h1>{{ page.title }}</h1><p>{{ page.data.message }}</p><p>{{ page.data.number }}</p></body></html>"#;
    const CONTEXT: &[u8] = br#"{"name":"An <exact> document","message":"<script>&","number":9007199254740993,"maximum":18446744073709551615,"minimum":-9223372036854775808,"fraction":1.5,"enabled":true,"items":["one","two"],"absent":null,"href":"/manual/?a=1&b=2"}"#;
    const DOCUMENT: &[u8] = br#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Document</title></head><body><h1>{{ name }}</h1><p>{{ message }}</p><p>{{ number }}</p><p>{{ maximum }}</p><p>{{ minimum }}</p><p>{{ fraction }}</p>{% if enabled %}<p>Enabled</p>{% endif %}{% for item in items %}<span>{{ item }}</span>{% endfor %}{% if absent is defined and not absent %}<p>Null</p>{% endif %}<a href="{{ href }}">Manual</a></body></html>"#;
    impl Directory {
        fn write(&self, name: &str, bytes: &[u8]) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        fn render(&self, extra: &[&str]) -> Output {
            let mut args = vec![
                "render",
                "--input",
                "input.json",
                "--template",
                "page.html",
                "--output",
                "out",
            ];
            args.extend_from_slice(extra);
            self.run(&args)
        }
        fn site(&self, extra: &[&str]) -> Output {
            let mut args = vec!["site", "--config", "project/site.json", "--output", "out"];
            args.extend_from_slice(extra);
            self.run(&args)
        }
    }
    fn success(output: &Output) -> Value {
        assert!(
            output.status.success(),
            "stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let value = super::json(output);
        // A repeated identical build finds its accepted tree in place: unchanged, nothing written.
        let outcome = &value["installation"]["outcome"];
        assert!(outcome == "new" || outcome == "unchanged", "{outcome}");
        assert_eq!(&value["installation_initial"]["outcome"], outcome);
        assert_eq!(value["installation"]["recovery"], Value::Null);
        value
    }
    fn snapshot(path: &Path) -> BTreeMap<String, Vec<u8>> {
        fn visit(root: &Path, path: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
            for entry in fs::read_dir(path).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    visit(root, &entry.path(), files);
                } else {
                    files.insert(
                        portable::relative_name(entry.path().strip_prefix(root).unwrap()),
                        fs::read(entry.path()).unwrap(),
                    );
                }
            }
        }
        let mut files = BTreeMap::new();
        visit(path, path, &mut files);
        files
    }

    #[cfg(feature = "watch")]
    #[test]
    fn watch_restart_preserves_last_good_and_foreign_recovery_state() {
        let directory = Directory::new();
        fs::write(directory.0.join("data.json"), br#"{"name":"Ada"}"#).unwrap();
        fs::write(directory.0.join("page.html"), b"<!doctype html><html><head><title>Watch</title></head><body><h1>{{ name }}</h1></body></html>").unwrap();
        let args = [
            "watch",
            "--input",
            "data.json",
            "--template",
            "page.html",
            "--output",
            "watched",
            "--ticks",
            "1",
        ];
        let first = directory.run(&args);
        assert!(
            first.status.success(),
            "{}",
            String::from_utf8_lossy(&first.stderr)
        );
        let original = snapshot(&directory.0.join("watched/current"));
        fs::write(directory.0.join("watched/notes.txt"), b"caller-owned notes").unwrap();
        let second = directory.run(&args);
        assert!(
            second.status.success(),
            "{}",
            String::from_utf8_lossy(&second.stderr)
        );
        assert_eq!(snapshot(&directory.0.join("watched/current")), original);
        let journal = directory.0.join("watched/.regen-recovery-current.json");
        assert!(!journal.exists());
        fs::write(&journal, b"foreign recovery state").unwrap();
        fs::write(directory.0.join("data.json"), br#"{"name":"Grace"}"#).unwrap();
        let refused = directory.run(&args);
        assert_eq!(
            refused.status.code(),
            Some(8),
            "{}",
            String::from_utf8_lossy(&refused.stderr)
        );
        let last: Value = serde_json::from_slice(
            refused
                .stdout
                .split(|byte| *byte == b'\n')
                .rfind(|line| !line.is_empty())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(last["event"], "watch_stopped");
        assert_eq!(last["status"]["latest_attempt"], "uncertain");
        assert_eq!(snapshot(&directory.0.join("watched/current")), original);
        assert_eq!(fs::read(journal).unwrap(), b"foreign recovery state");
        assert_eq!(
            fs::read(directory.0.join("watched/notes.txt")).unwrap(),
            b"caller-owned notes"
        );
    }

    #[cfg(all(feature = "watch", unix))]
    #[test]
    fn watch_cannot_create_output_through_a_symlinked_parent() {
        let directory = Directory::new();
        let outside = Directory::new();
        fs::write(directory.0.join("data.json"), br#"{"name":"Ada"}"#).unwrap();
        fs::write(directory.0.join("page.html"), b"<h1>{{ name }}</h1>").unwrap();
        fs::write(outside.0.join("sentinel"), b"outside root").unwrap();
        std::os::unix::fs::symlink(&outside.0, directory.0.join("linked")).unwrap();
        let before = snapshot(&outside.0);
        let refused = directory.run(&[
            "watch",
            "--input",
            "data.json",
            "--template",
            "page.html",
            "--output",
            "linked/watched",
            "--ticks",
            "1",
        ]);
        assert_eq!(refused.status.code(), Some(2));
        assert_eq!(json(&refused)["diagnostics"][0]["code"], "watch_output");
        assert_eq!(snapshot(&outside.0), before);
        assert!(!outside.0.join("watched").exists());
    }
    fn verify_receipts(directory: &Directory, value: &Value) {
        let files = snapshot(&directory.0.join("out"));
        let entries = value["inventory"]["entries"].as_array().unwrap();
        assert_eq!(entries.len(), files.len());
        for entry in entries {
            let artifact: ArtifactStorage =
                serde_json::from_value(entry["artifact"].clone()).unwrap();
            let destination = value["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["artifact_id"] == artifact.id())
                .unwrap();
            artifact
                .verify(&files[destination["relative_path"].as_str().unwrap()])
                .unwrap();
        }
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
    }
    fn hrefs(bytes: &[u8]) -> Vec<String> {
        use regen_render::html::{self, DomNode, NodeValue, ParsePolicy};
        fn visit(node: &DomNode, result: &mut Vec<String>) {
            if let NodeValue::Element {
                local, attributes, ..
            } = &node.value
                && local == "a"
            {
                for (namespace, name, value) in attributes {
                    if namespace.is_empty() && name == "href" {
                        result.push(value.clone());
                    }
                }
            }
            for child in &node.children {
                visit(child, result);
            }
        }
        let parsed = html::parse(
            bytes,
            "installed-document",
            &ParsePolicy::document_recovery(),
            &regen_core::contracts::Limits::bounded(),
            &regen_core::NeverCancel,
        )
        .unwrap();
        let mut result = Vec::new();
        visit(parsed.tree(), &mut result);
        result
    }
    fn document() -> Directory {
        let directory = Directory::new();
        directory.write("input.json", CONTEXT);
        directory.write("page.html", DOCUMENT);
        directory
    }
    fn config() -> Value {
        json!({"format":"regen.site-config/1","site_id":"cli-site",
            "site":{"title":"Guide","base_url":"https://example.org/guide/","default_language":"de"},
            "languages":[{"code":"de","name":"Deutsch","direction":"ltr","data":"de.json"},
                {"code":"en","name":"English","direction":"ltr","data":"en.json"}],
            "pages":[{"translation_id":"home","language":"de","slug":"","template":"page.html","data":"home-de.json"},
                {"translation_id":"home","language":"en","slug":"","template":"page.html","data":"home-en.json"}],
            "shared":"shared.json","assets":[{"resource":"style.css","destination":"assets/site.css"},
                {"resource":"unknown.bin","destination":"assets/unknown.bin"}],
            "mode":"offline","adapted_origins":[],"mount":"manual","root_context":"root.json"})
    }
    fn project() -> Directory {
        let directory = Directory::new();
        directory.write("project/site.json", &serde_json::to_vec(&config()).unwrap());
        for name in ["de.json", "en.json", "shared.json"] {
            directory.write(&format!("project/{name}"), b"{}");
        }
        directory.write("project/root.json", br#"{"extra":"root value"}"#);
        directory.write("project/home-de.json", br#"{"title":"Deutsch","description":"","data":{"message":"Hallo","number":9007199254740993}}"#);
        directory.write("project/home-en.json", br#"{"title":"English","description":"","data":{"message":"Hello","number":9007199254740993}}"#);
        directory.write("project/page.html", TEMPLATE);
        directory.write(
            "project/style.css",
            b"/* exact CRLF */\r\nbody { color: #123; }\r\n",
        );
        directory.write("project/unknown.bin", b"\0\xffopaque\r\n");
        directory
    }
    #[test]
    fn render_selects_a_named_capacity_and_states_it() {
        let directory = document();
        let bounded = success(&directory.render(&[]));
        assert_eq!(
            bounded["convenience"]["capacity"],
            "regen.site-capacity.bounded/2"
        );
        let large = success(&directory.render(&["--capacity", "large"]));
        assert_eq!(
            large["convenience"]["capacity"],
            "regen.site-capacity.large/2"
        );
        for name in ["huge", "regen.site-capacity.bounded/2"] {
            let output = directory.render(&["--capacity", name]);
            assert_eq!(output.status.code(), Some(2));
            let value = json(&output);
            assert_eq!(
                value.pointer("/diagnostics/0/code").and_then(Value::as_str),
                Some("site_capacity")
            );
            assert!(
                value
                    .pointer("/diagnostics/0/message")
                    .and_then(Value::as_str)
                    .is_some_and(|message| message.contains(name))
            );
        }
    }

    #[test]
    fn render_installs_direct_context_exact_values_native_observations_and_receipts() {
        let directory = document();
        let value = success(&directory.render(&[]));
        let html = fs::read_to_string(directory.0.join("out/index.html")).unwrap();
        for expected in [
            "An &lt;exact&gt; document",
            "&lt;script&gt;&amp;",
            "9007199254740993",
            "18446744073709551615",
            "-9223372036854775808",
            "1.5",
            "<p>Enabled</p>",
            "<span>one</span><span>two</span>",
            "<p>Null</p>",
        ] {
            assert!(html.contains(expected), "{expected}: {html}");
        }
        assert!(!html.contains("<script>"));
        assert_eq!(hrefs(html.as_bytes()), ["/manual/?a=1&b=2"]);
        let source = value["convenience"]["sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "document.json")
            .unwrap();
        let artifact: ArtifactStorage = serde_json::from_value(source["artifact"].clone()).unwrap();
        artifact.verify(CONTEXT).unwrap();
        let observations: Value =
            serde_json::from_slice(&fs::read(directory.0.join("out/regen-render.json")).unwrap())
                .unwrap();
        assert_eq!(observations, value["render"]);
        assert_eq!(observations["static_branches_are_runtime_coverage"], false);
        let events = observations["observations"].as_array().unwrap();
        for (pointer, token) in [
            ("/name", br#""An <exact> document""#.as_slice()),
            ("/number", b"9007199254740993".as_slice()),
            ("/enabled", b"true".as_slice()),
        ] {
            let event = events
                .iter()
                .find(|event| event["event"] == "lookup" && event["direct"]["pointer"] == pointer)
                .unwrap();
            let span = &event["direct"]["span"];
            assert_eq!(span["artifact_id"], artifact.id());
            assert_eq!(span["sha256"], sha256(CONTEXT));
            assert_eq!(
                &CONTEXT[span["start"].as_u64().unwrap() as usize
                    ..span["end"].as_u64().unwrap() as usize],
                token
            );
        }
        let template_id = format!("source-{}", sha256(b"document.html"));
        assert!(events.iter().any(|event| event["event"] == "evaluate"
            && event["span"]["artifact_id"] == template_id
            && event["span"]["sha256"] == sha256(DOCUMENT)));
        assert_eq!(
            snapshot(&directory.0.join("out"))
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["index.html", "regen-render.json"]
        );
        verify_receipts(&directory, &value);
        let before = snapshot(&directory.0.join("out"));
        let second = success(&directory.render(&[]));
        assert_eq!(
            second["convenience"]["request_id"],
            value["convenience"]["request_id"]
        );
        assert_eq!(snapshot(&directory.0.join("out")), before);
        let fresh = document();
        let third = success(&fresh.render(&[]));
        assert_eq!(
            third["convenience"]["request_id"],
            value["convenience"]["request_id"]
        );
        assert_eq!(snapshot(&fresh.0.join("out")), before);
    }
    #[test]
    fn name_only_context_is_the_actual_unwrapped_source() {
        let directory = document();
        let original = b"{\"name\":\"Ada\"}\n";
        directory.write("input.json", original);
        directory.write("page.html", b"<!doctype html><html lang=\"en\"><head><title>Hello</title></head><body><h1>Hello {{ name }}</h1></body></html>");
        let value = success(&directory.render(&[]));
        let html = fs::read_to_string(directory.0.join("out/index.html")).unwrap();
        assert!(html.contains("<h1>Hello Ada</h1>"));
        let source = &value["convenience"]["sources"][0]["artifact"];
        let artifact: ArtifactStorage = serde_json::from_value(source.clone()).unwrap();
        artifact.verify(original).unwrap();
        let event = value["render"]["observations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["event"] == "lookup" && event["direct"]["pointer"] == "/name")
            .unwrap();
        assert_eq!(event["direct"]["span"]["artifact_id"], artifact.id());
        assert_eq!(event["direct"]["span"]["sha256"], sha256(original));
        let first = snapshot(&directory.0.join("out"));
        // Physical root/input/template/output paths do not change logical operation identity.
        let relocated = Directory::new();
        relocated.write("nested/context.json", original);
        relocated.write(
            "nested/template.html",
            &fs::read(directory.0.join("page.html")).unwrap(),
        );
        let relocated_value = success(&relocated.run(&[
            "render",
            "--input",
            "nested/context.json",
            "--template",
            "nested/template.html",
            "--output",
            "elsewhere",
        ]));
        assert_eq!(
            value["convenience"]["request_id"],
            relocated_value["convenience"]["request_id"]
        );
        assert_eq!(snapshot(&relocated.0.join("elsewhere")), first);
        directory.write("input.json", b"{\"name\":\"Ada\"}\n\n");
        let changed = success(&directory.render(&[]));
        assert_ne!(
            value["convenience"]["request_id"],
            changed["convenience"]["request_id"]
        );
        let explicit = success(&directory.render(&["--request", "authored-request"]));
        assert_eq!(explicit["convenience"]["request_id"], "authored-request");
    }

    #[test]
    fn generic_template_closure_includes_imports_parents_and_exact_source_subjects() {
        let directory = document();
        directory.write("input.json", br#"{"name":"Ada <Lovelace>"}"#);
        directory.write("page.html", br#"{% extends "base.html" %}{% import "macros.html" as names %}{% block body %}{% include "part.html" %}{{ names::greet(name=name) }}{% endblock body %}"#);
        let base = b"<!doctype html><html lang=\"en\"><head><title>Hello</title></head><body>{% block body %}{% endblock body %}</body></html>";
        let part = b"<h1>{{ name }}</h1>";
        let macros = b"{% macro greet(name) %}<p>Hello {{ name }}</p>{% endmacro greet %}";
        directory.write("closure/base.html", base);
        directory.write("closure/part.html", part);
        directory.write("closure/macros.html", macros);
        let extra = [
            "--source",
            "base.html=closure/base.html",
            "--source",
            "part.html=closure/part.html",
            "--source",
            "macros.html=closure/macros.html",
        ];
        let value = success(&directory.render(&extra));
        let html = fs::read_to_string(directory.0.join("out/index.html")).unwrap();
        assert!(html.contains("<h1>Ada &lt;Lovelace&gt;</h1>"));
        assert!(html.contains("<p>Hello Ada &lt;Lovelace&gt;</p>"));
        let events = value["render"]["observations"].as_array().unwrap();
        for (name, bytes) in [
            ("base.html", base.as_slice()),
            ("part.html", part.as_slice()),
            ("macros.html", macros.as_slice()),
        ] {
            let id = format!("source-{}", sha256(name.as_bytes()));
            assert!(events.iter().any(|event| event["span"]["artifact_id"] == id
                && event["span"]["sha256"] == sha256(bytes)));
        }
        let before = snapshot(&directory.0.join("out"));
        directory.write("closure/part.html", b"<h2>{{ name }}</h2>");
        let changed = success(&directory.render(&extra));
        assert_ne!(
            value["convenience"]["request_id"],
            changed["convenience"]["request_id"]
        );
        assert_ne!(snapshot(&directory.0.join("out")), before);
        let good = snapshot(&directory.0.join("out"));
        directory.write("closure/part.html", b"{% if %}");
        assert!(!directory.render(&extra).status.success());
        assert_eq!(snapshot(&directory.0.join("out")), good);
        fs::remove_file(directory.0.join("closure/part.html")).unwrap();
        assert!(!directory.render(&extra).status.success());
        assert_eq!(snapshot(&directory.0.join("out")), good);
    }

    #[test]
    fn generic_missing_prerequisites_report_native_targets_without_ambient_loading() {
        let directory = document();
        success(&directory.render(&[]));
        let before = snapshot(&directory.0.join("out"));
        for (template, targets) in [
            (
                r#"{% extends "missing-base.html" %}"#,
                vec!["missing-base.html"],
            ),
            (
                r#"{% import "missing-macros.html" as names %}"#,
                vec!["missing-macros.html"],
            ),
            (
                r#"{% include "missing-part.html" %}"#,
                vec!["missing-part.html"],
            ),
            (
                r#"{% include ["missing-first.html", "missing-second.html"] %}"#,
                vec!["missing-first.html", "missing-second.html"],
            ),
        ] {
            for target in &targets {
                directory.write(target, b"ambient source must not load");
            }
            directory.write("page.html", template.as_bytes());
            let output = directory.render(&[]);
            assert_eq!(output.status.code(), Some(4));
            let diagnostics = super::json(&output)["provider_diagnostics"].to_string();
            for target in targets {
                assert!(diagnostics.contains(target), "{diagnostics}");
            }
            assert_eq!(snapshot(&directory.0.join("out")), before);
        }
        directory.write("page.html", br#"<!doctype html><html lang="en"><head><title>Fallback</title></head><body>{% include ["missing.html", "part.html"] %}{% include "optional.html" ignore missing %}</body></html>"#);
        directory.write("part.html", b"<p>{{ name }}</p>");
        success(&directory.render(&["--source", "part.html=part.html"]));
        assert!(
            fs::read_to_string(directory.0.join("out/index.html"))
                .unwrap()
                .contains("An &lt;exact&gt; document")
        );
    }

    #[test]
    fn generic_rejections_preserve_last_good_without_coercion_or_implicit_trust() {
        let directory = document();
        success(&directory.render(&[]));
        let before = snapshot(&directory.0.join("out"));
        directory.write("page.html", b"<!doctype html><html lang=\"en\"><head><title>Context</title></head><body>{{ name }}</body></html>");
        for invalid in [
            b"[]".as_slice(),
            br#"{"name":"one","name":"two"}"#,
            br#"{"name":"Ada","number":0.1}"#,
            b"{",
        ] {
            directory.write("input.json", invalid);
            let output = directory.render(&[]);
            assert!(!output.status.success());
            if invalid == br#"{"name":"Ada","number":0.1}"# {
                assert!(
                    super::json(&output)["provider_diagnostics"]
                        .to_string()
                        .contains("tera_number")
                );
            }
            assert_eq!(snapshot(&directory.0.join("out")), before);
        }
        directory.write("input.json", CONTEXT);
        for invalid in [
            br#"<!doctype html><html><head><title>Unsafe</title></head><body>{{ message | safe }}</body></html>"#.as_slice(),
            br#"<!doctype html><html><head><title>Unsafe</title></head><body><a href="javascript:{{ message }}">Go</a></body></html>"#,
            br#"<!doctype html><html><head><title>No environment</title></head><body>{{ get_env(name="HOME") }}</body></html>"#,
        ] {
            directory.write("page.html", invalid);
            assert!(!directory.render(&[]).status.success());
            assert_eq!(snapshot(&directory.0.join("out")), before);
        }
    }
    #[test]
    fn site_keeps_multilingual_mount_routes_and_exact_opaque_assets()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        let first = success(&directory.site(&[]));
        assert!(
            fs::read_to_string(directory.0.join("out/manual/index.html"))
                .unwrap()
                .contains("Deutsch")
        );
        assert!(
            fs::read_to_string(directory.0.join("out/manual/en/index.html"))
                .unwrap()
                .contains("English")
        );
        for (source, destination) in [("style.css", "site.css"), ("unknown.bin", "unknown.bin")] {
            assert_eq!(
                fs::read(directory.0.join(format!("project/{source}"))).unwrap(),
                fs::read(directory.0.join(format!("out/manual/assets/{destination}"))).unwrap()
            );
        }
        let rows = first
            .get("inventory")
            .and_then(Value::as_array)
            .ok_or("inventory missing")?;
        let installed = snapshot(&directory.0.join("out"));
        assert_eq!(rows.len(), installed.len());
        for row in rows {
            let path = row
                .get("path")
                .and_then(Value::as_str)
                .ok_or("inventory path missing")?;
            let bytes = installed.get(path).ok_or("listed file not installed")?;
            assert_eq!(row["bytes"], bytes.len());
            assert_eq!(row["sha256"], sha256(bytes));
        }
        assert!(
            rows.iter()
                .any(|r| r["resource"] == "style.css" && r["media_type"] == "text/css")
        );
        assert!(rows.iter().any(
            |r| r["resource"] == "unknown.bin" && r["media_type"] == "application/octet-stream"
        ));
        let before = snapshot(&directory.0.join("out"));
        let second = success(&directory.site(&[]));
        assert_eq!(
            first["convenience"]["request_id"],
            second["convenience"]["request_id"]
        );
        assert_eq!(snapshot(&directory.0.join("out")), before);
        let fresh = project();
        success(&fresh.site(&[]));
        assert_eq!(snapshot(&fresh.0.join("out")), before);
        Ok(())
    }
    #[cfg(feature = "evidence-zip")]
    #[test]
    fn a_failed_companion_stage_preserves_the_generation_and_interrupted_names_are_not_current()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        success(&directory.site(&["--evidence", "complete"]));
        let public = directory.0.join("out");
        let old = snapshot(&public);
        let private = directory.0.join(".regen/runs/out");
        let current = private.join("regen-evidence.zip");
        let previous = private.join("previous-regen-evidence.zip");
        let record = fs::read(&current)?;
        // A directory where the record would be set aside stops the build
        // after staging and before anything current changes.
        fs::create_dir(&previous)?;
        directory.write(
            "project/home-en.json",
            br#"{"title":"Updated","description":"","data":{"message":"Hello","number":42}}"#,
        );
        assert!(!directory.site(&["--evidence", "complete"]).status.success());
        assert_eq!(snapshot(&public), old);
        assert_eq!(fs::read(&current)?, record);
        assert!(previous.is_dir());
        fs::remove_dir(&previous)?;
        // On-disk state after an interrupted run staged and withdrew.
        let next = private.join("next-1-2-regen-evidence.zip");
        fs::copy(&current, &next)?;
        fs::rename(&current, &previous)?;
        success(&directory.site(&["--evidence", "none"]));
        assert!(!current.exists() && !next.exists() && !previous.exists());
        assert!(fs::read_to_string(public.join("manual/en/index.html"))?.contains("Updated"));
        Ok(())
    }
    fn private_names(private: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(private)
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok()?.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
    #[test]
    fn first_installers_cannot_enter_while_the_output_is_locked()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        let lock_dir = directory.0.join(".regen/cache/site/out");
        fs::create_dir_all(&lock_dir)?;
        let lock = fs::File::create_new(lock_dir.join("regen-run.lock"))?;
        lock.lock()?;
        for level in ["none", "summary"] {
            let result = directory.site(&["--evidence", level]);
            assert!(!result.status.success());
            assert!(String::from_utf8_lossy(&result.stdout).contains("site_build_running"));
            assert!(!directory.0.join("out").exists());
            assert!(!directory.0.join(".regen/runs").exists());
        }
        drop(lock);
        success(&directory.site(&["--evidence", "summary"]));
        assert!(
            directory
                .0
                .join(".regen/runs/out/regen-summary.json")
                .is_file()
        );
        Ok(())
    }

    /// A second process holding the output's record lock, as a build does from
    /// staging its record to publishing it, makes every other build of that
    /// output refuse before it changes the site or the record.
    #[cfg(feature = "evidence-zip")]
    #[test]
    fn a_build_refuses_while_another_build_holds_the_record_lock()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        success(&directory.site(&["--evidence", "complete"]));
        let public = directory.0.join("out");
        let old = snapshot(&public);
        let private = directory.0.join(".regen/runs/out");
        let record = fs::read(private.join("regen-evidence.zip"))?;
        let names = private_names(&private);
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(directory.0.join(".regen/cache/site/out/regen-run.lock"))?;
        lock.try_lock()?;
        directory.write(
            "project/home-en.json",
            br#"{"title":"Updated","description":"","data":{"message":"Hello","number":42}}"#,
        );
        for level in ["none", "summary", "complete"] {
            let output = directory.site(&["--evidence", level]);
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                !output.status.success() && text.contains("site_build_running"),
                "{level}: {text}"
            );
            assert_eq!(snapshot(&public), old, "{level}");
            assert_eq!(fs::read(private.join("regen-evidence.zip"))?, record);
            assert_eq!(private_names(&private), names, "{level}");
        }
        drop(lock);
        success(&directory.site(&["--evidence", "none"]));
        assert!(!private.join("regen-evidence.zip").exists());
        assert!(fs::read_to_string(public.join("manual/en/index.html"))?.contains("Updated"));
        Ok(())
    }
    /// Two real builds of one output race: one keeps a complete record, the
    /// other installs other pages without one. Whatever the interleaving, a
    /// current record binds exactly the installed files, and a build that
    /// reports success with a record left that record current.
    #[cfg(feature = "evidence-zip")]
    #[test]
    fn racing_builds_never_leave_a_record_beside_other_pages()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        directory.write(
            "project/other-en.json",
            br#"{"title":"Other","description":"","data":{"message":"Other","number":7}}"#,
        );
        let private = directory.0.join(".regen/runs/out");
        let public = directory.0.join("out");
        let spawn = |extra: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_regen"))
                .args(["site", "--root"])
                .arg(&directory.0)
                .args(["--config", "project/site.json", "--output", "out", "--json"])
                .args(extra)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
        };
        for round in 0..12 {
            let first = spawn(&["--evidence", "complete"])?;
            let second = spawn(&[
                "--evidence",
                "none",
                "--source",
                "home-en.json=project/other-en.json",
            ])?;
            let (first, second) = (first.wait_with_output()?, second.wait_with_output()?);
            // A build may also find the other's installation in progress and
            // refuse; every refusal says why.
            for output in [&first, &second] {
                assert!(
                    output.status.success()
                        || json(output).pointer("/diagnostics/0/code").is_some()
                        || output.status.code() == Some(8)
                            && json(output).get("installation").is_some(),
                    "round {round}: {:?}",
                    output.status
                );
            }
            let current = private.join("regen-evidence.zip");
            if current.exists() {
                let manifest = Command::new(env!("CARGO_BIN_EXE_regen"))
                    .args(["evidence", "read"])
                    .arg(&current)
                    .arg("manifest.json")
                    .stdin(std::process::Stdio::null())
                    .output()?;
                assert!(manifest.status.success());
                let manifest: Value = serde_json::from_slice(&manifest.stdout)?;
                let installed = snapshot(&public);
                let outputs = manifest
                    .get("outputs")
                    .and_then(Value::as_array)
                    .ok_or("record outputs")?;
                assert_eq!(outputs.len(), installed.len(), "round {round}");
                for row in outputs {
                    let bytes = installed
                        .get(row.get("key").and_then(Value::as_str).ok_or("output key")?)
                        .ok_or("bound file not installed")?;
                    assert_eq!(
                        row.get("sha256"),
                        Some(&json!(sha256(bytes))),
                        "round {round}"
                    );
                }
            } else {
                assert!(
                    !first.status.success() || second.status.success(),
                    "round {round}"
                );
            }
        }
        Ok(())
    }
    /// A build at `none` neither reads nor verifies private records: an
    /// unreadable record and the entire inspection copy are set aside.
    #[cfg(feature = "evidence-zip")]
    #[test]
    fn an_evidence_free_build_sets_records_aside_without_reading_them()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        success(&directory.site(&["--evidence", "complete"]));
        let private = directory.0.join(".regen/runs/out");
        fs::write(private.join("regen-evidence.zip"), b"not a record")?;
        directory.write(
            ".regen/runs/out/inspection/manual/regen-site.json",
            b"changed",
        );
        directory.write(
            ".regen/runs/out/inspection/manual/regen-site-pages/page-1.json",
            b"{}",
        );
        directory.write(".regen/runs/out/inspection/notes.txt", b"mine");
        directory.write(
            ".regen/runs/out/inspection/manual/regen-site-pages/notes.json",
            b"mine too",
        );
        success(&directory.site(&["--evidence", "none"]));
        let names = private_names(&private);
        assert!(
            !names
                .iter()
                .any(|n| n.contains("regen-evidence.zip") || n == "inspection"),
            "{names:?}"
        );
        let withdrawn: Vec<_> = names
            .iter()
            .filter(|n| n.starts_with("withdrawn-inspection-"))
            .collect();
        assert_eq!(withdrawn.len(), 1, "{names:?}");
        let kept = private.join(withdrawn.first().ok_or("no withdrawn copy")?);
        assert_eq!(
            fs::read(kept.join("manual/regen-site-pages/notes.json"))?,
            b"mine too"
        );
        assert_eq!(fs::read(kept.join("manual/regen-site.json"))?, b"changed");
        assert_eq!(
            fs::read(kept.join("manual/regen-site-pages/page-1.json"))?,
            b"{}"
        );
        assert_eq!(fs::read(kept.join("notes.txt"))?, b"mine");
        Ok(())
    }
    #[test]
    fn run_counts_the_manifest_and_does_not_report_unperformed_readback()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        directory.write("regen.project.json", br#"{"format":"regen.project/1","kind":"site","config":"project/site.json","input":null,"template":null,"resources":{},"output":"out"}"#);
        let site = success(&directory.site(&["--verify"]));
        let run = success(&directory.run(&["run", "--verify"]));
        let reads = |v: &Value| v.pointer("/trust/inputs/read").and_then(Value::as_u64);
        assert_eq!(
            reads(&run),
            Some(reads(&site).ok_or("missing read count")? + 1)
        );
        fs::create_dir(directory.0.join(".regen-stage-out"))?;
        let refused = directory.run(&["run"]);
        assert!(!refused.status.success());
        assert_eq!(
            json(&refused).pointer("/trust/installed"),
            Some(&json!({"recognized":0,"read":0}))
        );
        Ok(())
    }

    #[test]
    fn removed_mode_names_only_applicable_replacements() -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        let site = directory.site(&["--mode", "quick"]);
        assert!(!site.status.success());
        assert!(site.stderr.is_empty());
        assert!(String::from_utf8_lossy(&site.stdout).contains("--evidence none"));
        let preview = directory.run(&["preview", "--mode", "dev"]);
        let message = format!(
            "{}{}",
            String::from_utf8_lossy(&preview.stdout),
            String::from_utf8_lossy(&preview.stderr)
        );
        assert!(
            !preview.status.success()
                && message.contains("--mode")
                && !message.contains("--evidence"),
            "{message}"
        );
        directory.write("regen.project.json", br#"{"format":"regen.project/1","kind":"site","config":"project/site.json","input":null,"template":null,"resources":{},"output":"out"}"#);
        directory.write("project/page.html", b"{% include \"absent.html\" %}");
        let run = directory.run(&["run"]);
        let message = format!(
            "{}{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(
            !run.status.success()
                && message.contains("absent.html")
                && message.contains("project's resources"),
            "{message}"
        );
        Ok(())
    }
    /// A template prerequisite outside the site's closure names `--source`.
    #[test]
    fn a_missing_template_prerequisite_names_the_source_option() {
        let directory = project();
        directory.write(
            "project/page.html",
            br#"<!doctype html><html><head><title>t</title></head><body>{% include "fragment.html" %}</body></html>"#,
        );
        let output = directory.site(&[]);
        assert!(output.stderr.is_empty());
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(!output.status.success());
        assert!(
            text.contains("fragment.html")
                && text.contains("declare template prerequisites with --source NAME=FILE"),
            "{text}"
        );
    }
    /// Generated pages and captured sources both cross the old shared cap.
    #[test]
    fn site_summary_admits_more_than_the_legacy_shared_count()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = Directory::new();
        let pages: Vec<_> = (0..1025)
            .map(|i| {
                let slug = if i == 0 { String::new() } else { format!("p{i}") };
                json!({"translation_id":format!("p{i}"),"language":"en","slug":slug,"template":"page.html","data":format!("p{i}.json")})
            })
            .collect();
        let config = json!({"format":"regen.site-config/1","site_id":"many","site":{"title":"Many","base_url":"https://example.org","default_language":"en"},
            "languages":[{"code":"en","name":"English","direction":"ltr","data":"en.json"}],"pages":pages,
            "shared":"shared.json","assets":[],"mode":"deployed","adapted_origins":[]});
        directory.write("project/site.json", &serde_json::to_vec(&config)?);
        for name in ["en.json", "shared.json"] {
            directory.write(&format!("project/{name}"), b"{}");
        }
        for i in 0..1025 {
            directory.write(
                &format!("project/p{i}.json"),
                br#"{"title":"t","description":""}"#,
            );
        }
        directory.write("project/page.html", b"<!doctype html><html><head><title>{{ page.title }}</title></head><body></body></html>");
        let output = success(&directory.site(&["--evidence", "summary"]));
        assert_eq!(
            output
                .pointer("/convenience/capacity")
                .and_then(Value::as_str),
            Some("regen.site-capacity.bounded/2")
        );
        assert!(directory.0.join("out/p1024/index.html").is_file());
        assert!(directory.0.join("out/sitemap.xml").is_file());
        assert!(
            directory
                .0
                .join(".regen/runs/out/regen-summary.json")
                .is_file()
        );
        Ok(())
    }

    #[test]
    fn workers_deliver_the_same_site_and_the_same_summary() -> Result<(), Box<dyn std::error::Error>>
    {
        // `REGEN_SITE_WORKERS` sets the number of page workers of a process
        // (1 to 8); one worker is the single-threaded build.
        type Built = (BTreeMap<String, Vec<u8>>, Vec<u8>);
        let site = |workers: &str| -> Result<Built, Box<dyn std::error::Error>> {
            let directory = Directory::new();
            let pages: Vec<_> = (0..200)
                .map(|i| {
                    let slug = if i == 0 { String::new() } else { format!("p{i}") };
                    json!({"translation_id":format!("p{i}"),"language":"en","slug":slug,"template":"page.html","data":format!("p{i}.json")})
                })
                .collect();
            let config = json!({"format":"regen.site-config/1","site_id":"workers","site":{"title":"Workers","base_url":"https://example.org","default_language":"en"},
                "languages":[{"code":"en","name":"English","direction":"ltr","data":"en.json"}],"pages":pages,
                "shared":"shared.json","assets":[],"mode":"deployed","adapted_origins":[]});
            directory.write("project/site.json", &serde_json::to_vec(&config)?);
            directory.write("project/en.json", b"{}");
            directory.write("project/shared.json", br#"{"note":"Shared <text> & more"}"#);
            for i in 0..200 {
                let next = if i == 199 {
                    "/".to_owned()
                } else {
                    format!("/p{}/", i + 1)
                };
                directory.write(
                    &format!("project/p{i}.json"),
                    &serde_json::to_vec(&json!({"title":format!("Page {i}"),"description":format!("About {i}"),"next":next}))?,
                );
            }
            directory.write("project/page.html", br#"<!doctype html><html><head><title>{{ page.title }}</title></head><body><main id="main"><h1>{{ page.title }}</h1><p>{{ page.description }}</p><p>{{ shared.note }}</p><a href="{{ page.next }}#main">Next</a></main></body></html>"#);
            let output = Command::new(env!("CARGO_BIN_EXE_regen"))
                .env("REGEN_SITE_WORKERS", workers)
                .args(["site", "--root"])
                .arg(&directory.0)
                .args([
                    "--config",
                    "project/site.json",
                    "--output",
                    "out",
                    "--evidence",
                    "summary",
                    "--json",
                ])
                .output()?;
            success(&output);
            let summary = fs::read(directory.0.join(".regen/runs/out/regen-summary.json"))?;
            Ok((snapshot(&directory.0.join("out")), summary))
        };
        let (one, summary) = site("1")?;
        assert_eq!(one.len(), 201);
        for workers in ["2", "8"] {
            let (many, other) = site(workers)?;
            assert!(one == many, "{workers} workers");
            assert_eq!(
                String::from_utf8_lossy(&summary),
                String::from_utf8_lossy(&other),
                "{workers} workers"
            );
        }
        Ok(())
    }
    #[test]
    fn site_capacity_and_evidence_never_change_delivered_bytes() {
        let directory = project();
        success(&directory.site(&[]));
        let plain = snapshot(&directory.0.join("out"));
        assert_eq!(plain.len(), 5);
        assert!(plain.keys().all(|p| p.ends_with(".html")
            || p.ends_with("sitemap.xml")
            || p.starts_with("manual/assets/")));
        // A plain installation keeps its private cache but creates no run record.
        assert!(!directory.0.join(".regen/runs").exists());
        assert!(
            directory
                .0
                .join(".regen/cache/site/out/installed.json")
                .is_file()
        );
        for bytes in plain.values() {
            assert!(
                !bytes
                    .windows(b"regen-source-binding/1".len())
                    .any(|w| w == b"regen-source-binding/1")
            );
        }
        for level in ["summary", "complete", "none"] {
            let out = directory.site(&["--evidence", level]);
            if level == "complete" && !cfg!(feature = "evidence-zip") {
                assert!(!out.status.success());
                continue;
            }
            let result = success(&out);
            assert_eq!(
                result.pointer("/evidence/level").and_then(Value::as_str),
                Some(level)
            );
            let dir = directory.0.join(".regen/runs/out");
            assert_eq!(dir.join("regen-summary.json").is_file(), level == "summary");
            assert_eq!(
                dir.join("regen-evidence.zip").is_file(),
                level == "complete"
            );
            assert_eq!(snapshot(&directory.0.join("out")), plain);
        }
        success(&directory.site(&["--capacity", "large"]));
        assert_eq!(snapshot(&directory.0.join("out")), plain);
        for (mode, replacement) in [
            ("quick", "--evidence none"),
            ("dev", "--evidence complete"),
            ("full", "--evidence complete"),
        ] {
            let output = directory.site(&["--mode", mode]);
            assert_eq!(output.status.code(), Some(2));
            assert!(output.stderr.is_empty());
            assert!(String::from_utf8_lossy(&output.stdout).contains(replacement));
        }
        for name in [
            "huge",
            "Large",
            "regen.site-capacity.large/1",
            "regen.site-capacity.large/2",
        ] {
            let output = directory.site(&["--capacity", name]);
            assert_eq!(output.status.code(), Some(2));
            assert_eq!(
                json(&output)
                    .pointer("/diagnostics/0/code")
                    .and_then(Value::as_str),
                Some("site_capacity")
            );
        }
        assert_eq!(snapshot(&directory.0.join("out")), plain);
    }
    #[cfg(feature = "evidence-zip")]
    #[test]
    fn invalid_sites_are_refused_at_every_evidence_level() -> Result<(), Box<dyn std::error::Error>>
    {
        let directory = project();
        let valid = snapshot(&directory.0.join("project"));
        let cases: &[(&str, &[u8], &str)] = &[
            ("page.html", b"<script>{{ page.title }}</script>", "unsafe_html_context"),
            ("page.html", b"<p>{{ page.title | safe }}</p>", "untrusted_safe"),
            ("page.html", br#"{% import "missing.html" as x %}"#, "missing.html"),
            ("home-en.json", br#"{"title":"one","title":"two","description":""}"#, "duplicate"),
            ("page.html", br#"<!doctype html><html><head><title>x</title></head><body><img src="absent.png"></body></html>"#, "absent.png"),
            ("page.html", br#"<!doctype html><html><head><title>x</title></head><body>{% if language.code == "de" %}<a href="en/index.html#absent">other</a>{% endif %}</body></html>"#, "#absent"),
            ("page.html", br#"<p>{{ forgotten::home() }}</p>"#, "Macro namespace"),
        ];
        for (name, broken, cause) in cases {
            directory.write(&format!("project/{name}"), broken);
            for level in ["none", "summary", "complete"] {
                let result = directory.site(&["--evidence", level]);
                assert!(!result.status.success(), "{level}: {cause}");
                assert!(result.stderr.is_empty(), "{level}: {cause}");
                assert!(json(&result).to_string().contains(cause));
            }
            directory.write(
                &format!("project/{name}"),
                valid.get(*name).ok_or("missing fixture file")?,
            );
        }
        Ok(())
    }
    #[test]
    fn explicit_prerequisites_are_root_relative_and_changed_invalid_sources_preserve_last_good() {
        let directory = project();
        directory.write("project/page.html", br#"<!doctype html><html><head><title>{{ page.title }}</title></head><body>{% include "fragment.html" %}</body></html>"#);
        directory.write("outside/part.html", b"<p>{{ page.title }}</p>");
        // Even an existing adjacent template is not an implicit prerequisite.
        directory.write(
            "project/fragment.html",
            b"<p>Ambient file must not load</p>",
        );
        let missing = directory.site(&[]);
        assert!(!missing.status.success());
        assert!(
            super::json(&missing)["provider_diagnostics"]
                .to_string()
                .contains("fragment.html")
        );
        assert!(!directory.0.join("out").exists());
        let first = success(&directory.site(&["--source", "fragment.html=outside/part.html"]));
        let before = snapshot(&directory.0.join("out"));
        directory.write("outside/part.html", b"<p>Changed {{ page.title }}</p>");
        let changed = success(&directory.site(&["--source", "fragment.html=outside/part.html"]));
        assert_ne!(
            first["convenience"]["request_id"],
            changed["convenience"]["request_id"]
        );
        assert_ne!(snapshot(&directory.0.join("out")), before);
        let good = snapshot(&directory.0.join("out"));
        directory.write("outside/part.html", b"{% if %}");
        assert!(
            !directory
                .site(&["--source", "fragment.html=outside/part.html"])
                .status
                .success()
        );
        assert_eq!(snapshot(&directory.0.join("out")), good);
        fs::remove_file(directory.0.join("outside/part.html")).unwrap();
        assert!(
            !directory
                .site(&["--source", "fragment.html=outside/part.html"])
                .status
                .success()
        );
        assert_eq!(snapshot(&directory.0.join("out")), good);
    }
    #[test]
    fn source_overrides_and_explicit_requests_bind_effective_bytes_without_physical_paths() {
        let directory = project();
        let initial = success(&directory.site(&[]));
        directory.write(
            "override.json",
            &fs::read(directory.0.join("project/home-en.json")).unwrap(),
        );
        let same = success(&directory.site(&["--source", "home-en.json=override.json"]));
        assert_eq!(
            initial["convenience"]["request_id"],
            same["convenience"]["request_id"]
        );
        directory.write("override.json", br#"{"title":"Changed","description":"","data":{"message":"Hello","number":9007199254740993}}"#);
        let changed = success(&directory.site(&["--source", "home-en.json=override.json"]));
        assert_ne!(
            same["convenience"]["request_id"],
            changed["convenience"]["request_id"]
        );
        let explicit = success(&directory.site(&[
            "--source",
            "home-en.json=override.json",
            "--request",
            "caller-request",
        ]));
        assert_eq!(explicit["convenience"]["request_id"], "caller-request");
        assert_eq!(explicit["convenience"]["generated"]["request"], false);
        assert!(
            fs::read_to_string(directory.0.join("out/manual/en/index.html"))
                .unwrap()
                .contains("Changed")
        );
        let before_config_change = success(&directory.site(&[]));
        let exact_config = fs::read(directory.0.join("project/site.json")).unwrap();
        let mut whitespace_change = exact_config.clone();
        whitespace_change.push(b'\n');
        directory.write("project/site.json", &whitespace_change);
        let changed_config = success(&directory.site(&[]));
        assert_ne!(
            before_config_change["convenience"]["request_id"],
            changed_config["convenience"]["request_id"]
        );
        directory.write("project/site.json", &exact_config);
        let mut deployed = config();
        deployed["mode"] = json!("deployed");
        directory.write("project/site.json", &serde_json::to_vec(&deployed).unwrap());
        let changed_mode = success(&directory.site(&[]));
        assert_ne!(
            before_config_change["convenience"]["request_id"],
            changed_mode["convenience"]["request_id"]
        );
        assert!(!directory.0.join("out/manual/offline-packet.json").exists());
    }
    #[test]
    fn prior_journal_is_not_recovered_or_modified() {
        let directory = document();
        success(&directory.render(&[]));
        let before = snapshot(&directory.0.join("out"));
        directory.write(".regen-recovery-out.json", b"foreign retained state");
        let output = directory.render(&[]);
        assert_eq!(output.status.code(), Some(8));
        assert_eq!(snapshot(&directory.0.join("out")), before);
        assert_eq!(
            fs::read(directory.0.join(".regen-recovery-out.json")).unwrap(),
            b"foreign retained state"
        );
    }
    #[test]
    fn control_resource_and_portable_case_output_overlaps_reject_without_effects() {
        let directory = document();
        for args in [
            vec![
                "render",
                "--input",
                "input.json",
                "--template",
                "page.html",
                "--output",
                "input.json",
            ],
            vec![
                "render",
                "--input",
                "input.json",
                "--template",
                "page.html",
                "--output",
                "PAGE.HTML",
            ],
            vec![
                "site",
                "--config",
                "project/site.json",
                "--output",
                "PROJECT",
            ],
            vec![
                "render",
                "--input",
                "input.json",
                "--template",
                "page.html",
                "--output",
                "out",
                "--source",
                "part.html=OUT/part.html",
            ],
        ] {
            assert!(!directory.run(&args).status.success());
            assert_eq!(fs::read(directory.0.join("input.json")).unwrap(), CONTEXT);
            assert_eq!(fs::read(directory.0.join("page.html")).unwrap(), DOCUMENT);
        }
        let project = project();
        let mut configuration = config();
        configuration["shared"] = json!("out/data.json");
        project.write(
            "project/site.json",
            &serde_json::to_vec(&configuration).unwrap(),
        );
        let output = project.run(&[
            "site",
            "--config",
            "project/site.json",
            "--output",
            "project/out",
        ]);
        assert!(!output.status.success());
        assert_eq!(
            super::json(&output)["diagnostics"][0]["code"],
            "input_output_overlap"
        );
    }
    #[test]
    fn invalid_data_collisions_media_conflicts_and_ungranted_safe_keep_last_good() {
        let directory = project();
        success(&directory.site(&[]));
        let before = snapshot(&directory.0.join("out"));
        let mut cases = Vec::new();
        let mut collision = config();
        collision["assets"][1]["destination"] = json!("assets/SITE.css");
        cases.push(collision);
        let mut media = config();
        media["assets"]
            .as_array_mut()
            .unwrap()
            .push(json!({"resource":"style.css","destination":"assets/other.png"}));
        cases.push(media);
        let mut trust = config();
        trust["trusted_safe_inputs"] = json!(["page.html"]);
        cases.push(trust);
        let mut reserved = config();
        reserved["root_context"] = json!("reserved.json");
        directory.write("project/reserved.json", br#"{"page":"shadow"}"#);
        cases.push(reserved);
        for configuration in cases {
            directory.write(
                "project/site.json",
                &serde_json::to_vec(&configuration).unwrap(),
            );
            assert!(!directory.site(&[]).status.success());
            assert_eq!(snapshot(&directory.0.join("out")), before);
        }
        directory.write("project/site.json", &serde_json::to_vec(&config()).unwrap());
        for invalid in [
            b"[]".as_slice(),
            br#"{"title":"duplicate","title":"again","description":""}"#,
            br#"{"title":42,"description":""}"#,
        ] {
            directory.write("project/home-en.json", invalid);
            assert!(!directory.site(&[]).status.success());
            assert_eq!(snapshot(&directory.0.join("out")), before);
        }
        directory.write("project/home-en.json", DATA);
        directory.write("project/page.html", br#"<!doctype html><html><head><title>{{ page.title }}</title></head><body>{{ page.data.message | safe }}</body></html>"#);
        assert!(!directory.site(&[]).status.success());
        assert_eq!(snapshot(&directory.0.join("out")), before);
    }
    #[cfg(feature = "evidence-zip")]
    #[test]
    fn configured_editor_binds_mounted_mixed_pages_and_only_selected_originals()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        let mut site = config();
        let pages = site
            .get_mut("pages")
            .and_then(Value::as_array_mut)
            .ok_or("pages")?;
        for language in ["de", "en"] {
            pages.push(json!({"translation_id":"agents","language":language,"slug":"",
                "file":"agents.txt","template":"parts/agents+text.tera","data":format!("home-{language}.json")}));
        }
        site.as_object_mut()
            .ok_or("config")?
            .insert("minify".into(), json!({"css":true}));
        let config_bytes = serde_json::to_vec(&site)?;
        directory.write("project/site.json", &config_bytes);
        directory.write("selected/home.json", DATA);
        directory.write("selected/plain.tera", b"{{ page.title }}");
        let overrides = [
            "--source",
            "home-en.json=selected/home.json",
            "--source",
            "parts/agents+text.tera=selected/plain.tera",
        ];
        let mut build = overrides.to_vec();
        build.extend(["--evidence", "complete"]);
        success(&directory.site(&build));
        let before = snapshot(&directory.0.join("out"));
        let inspect = |root: &str, report: &str, bindings: &[&str]| {
            let mut args = vec!["editor-session", "--report-root", root, "--report", report];
            args.extend_from_slice(bindings);
            args.extend(["--config", "project/site.json", "--capacity", "bounded"]);
            directory.run(&args)
        };
        let report = "manual/regen-site.json";
        let selected = inspect("out", report, &overrides);
        assert!(selected.status.success(), "{}", json(&selected));
        let catalog = json(&selected);
        assert_eq!(
            catalog.get("format"),
            Some(&json!("regen.editor-session/2"))
        );
        assert_eq!(catalog.get("live"), Some(&json!(false)));
        assert_eq!(catalog.get("site_id"), Some(&json!("cli-site")));
        let index = Path::new(
            catalog
                .pointer("/report/root")
                .and_then(Value::as_str)
                .ok_or("report root")?,
        )
        .join(report);
        assert_eq!(
            catalog.pointer("/report/sha256"),
            Some(&json!(sha256(&fs::read(&index)?)))
        );
        let sources = catalog
            .get("sources")
            .and_then(Value::as_array)
            .ok_or("sources")?;
        let locator = |name: &str| {
            let id = format!("source-{}", sha256(name.as_bytes()));
            sources
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(&id))
                .and_then(|row| row.get("path"))
                .and_then(Value::as_str)
        };
        assert_eq!(locator("home-en.json"), Some("selected/home.json"));
        assert_eq!(
            locator("parts/agents+text.tera"),
            Some("selected/plain.tera")
        );
        assert_eq!(locator("page.html"), Some("project/page.html"));
        assert_eq!(locator("root.json"), Some("project/root.json"));
        assert_eq!(locator("style.css"), None);
        assert_eq!(locator("unknown.bin"), None);
        assert_eq!(sources.len(), 9);
        assert_eq!(snapshot(&directory.0.join("out")), before);
        for bad in [
            inspect(
                "out",
                report,
                &["--source", "parts/agents+text.tera=selected/plain.tera"],
            ),
            inspect("missing", report, &overrides),
            inspect("project", report, &overrides),
            inspect("out", "regen-site.json", &overrides),
            inspect("out", report, &["--source", "home-en.json=../escape.json"]),
            inspect("out", report, &["--source", "home-en.json=.regen/secret"]),
        ] {
            assert!(!bad.status.success(), "{}", json(&bad));
        }
        for (path, changed) in [
            (
                "project/site.json",
                [config_bytes.as_slice(), b"\n"].concat(),
            ),
            ("selected/home.json", b"{}".to_vec()),
            ("project/page.html", b"changed template".to_vec()),
            ("out/manual/en/agents.txt", b"changed output".to_vec()),
        ] {
            let saved = fs::read(directory.0.join(path))?;
            directory.write(path, &changed);
            let refused = inspect("out", report, &overrides);
            assert!(!refused.status.success(), "{path}");
            assert_eq!(
                json(&refused).pointer("/diagnostics/0/code"),
                Some(&json!("editor_generation"))
            );
            directory.write(path, &saved);
        }
        directory.write("selected/home.json", &vec![b' '; 8 * 1024 * 1024 + 1]);
        assert_eq!(inspect("out", report, &overrides).status.code(), Some(5));
        directory.write("selected/home.json", DATA);
        fs::write(index, b"{}")?;
        assert!(!inspect("out", report, &overrides).status.success());
        Ok(())
    }

    #[cfg(feature = "evidence-zip")]
    #[test]
    fn configured_editor_keeps_the_rebuild_command_in_json_under_a_long_root()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = Directory::new();
        let name = "project".repeat(12);
        success(&directory.run(&["init", "--kind", "site", "--output", &name]));
        let project = Directory(directory.0.join(name));
        let inspect = || -> Result<(), Box<dyn std::error::Error>> {
            let refused = project.run(&[
                "editor-session",
                "--report-root",
                "public",
                "--report",
                "regen-site.json",
                "--config",
                "site.json",
                "--source",
                "components.html=components.html",
                "--source",
                "reader.js=reader.js",
                "--source",
                "presentation.js.html=presentation.js",
            ]);
            assert!(!refused.status.success());
            let failure = json(&refused);
            let message = failure
                .pointer("/diagnostics/0/message")
                .and_then(Value::as_str)
                .ok_or("diagnostic")?;
            assert!(
                message.contains("regen run --root . --evidence complete"),
                "{message}"
            );
            assert!(message.contains("regen site"), "{message}");
            assert_eq!(message.matches("--evidence complete").count(), 1);
            assert!(!message.contains('…'), "{message}");
            Ok(())
        };
        for level in ["none", "summary"] {
            success(&project.run(&["run", "--evidence", level]));
            inspect()?;
        }
        success(&project.run(&["run", "--evidence", "complete"]));
        project.write("home.json", b"{}");
        inspect()
    }

    #[cfg(feature = "evidence-zip")]
    #[test]
    fn configured_editor_opens_a_starter_run_with_project_resource_bindings()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = Directory::new();
        success(&directory.run(&["init", "--kind", "site", "--output", "starter"]));
        let starter = Directory(directory.0.join("starter"));
        let run = starter.run(&["run", "--evidence", "complete"]);
        assert!(run.status.success(), "{}", json(&run));
        let mut args = vec![
            "editor-session",
            "--report-root",
            "public",
            "--report",
            "regen-site.json",
            "--config",
            "site.json",
        ];
        // Project resources are explicit: the report cannot supply their file names.
        assert!(!starter.run(&args).status.success());
        args.extend([
            "--source",
            "components.html=components.html",
            "--source",
            "reader.js=reader.js",
            "--source",
            "presentation.js.html=presentation.js",
        ]);
        let selected = starter.run(&args);
        assert!(selected.status.success(), "{}", json(&selected));
        let catalog = json(&selected);
        let sources = catalog
            .get("sources")
            .and_then(Value::as_array)
            .ok_or("sources")?;
        for file in [
            "home.json",
            "page.html",
            "presentation.js",
            "components.html",
            "site.json",
        ] {
            let row = sources
                .iter()
                .find(|row| row.get("path").and_then(Value::as_str) == Some(file))
                .ok_or(file)?;
            assert_eq!(
                row.get("sha256"),
                Some(&json!(sha256(&fs::read(starter.0.join(file))?)))
            );
        }
        assert!(!starter.0.join("public/regen-site.json").exists());
        assert!(!starter.0.join("public/editor-session.json").exists());
        Ok(())
    }

    #[cfg(feature = "evidence-zip")]
    #[test]
    fn explicit_deployed_context_static_inventory_and_original_lineage_remain_native()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project();
        let mut configuration = config();
        configuration["mode"] = json!("deployed");
        configuration["static_inventory"] = json!("static.json");
        configuration["adapted_origins"] = json!([{"data":"home-en.json","pointer":"/data/message",
            "source":"original.txt","start":0,"end":5,"source_pointer":null,
            "adapter":{"id":"declared-example-adapter","version":"1.0.0","sha256":sha256(b"adapter")}}]);
        directory.write("project/original.txt", b"Hello original source");
        directory.write(
            "project/static.json",
            br#"{"format":"regen.site-static-inventory/1","entries":[]}"#,
        );
        directory.write("project/page.html", br#"<!doctype html><html><head><title>{{ page.title }}</title></head><body><p>{{ extra }}</p><a href="{{ site_root }}">Home</a><p>{{ page.data.message }}</p></body></html>"#);
        directory.write(
            "project/site.json",
            &serde_json::to_vec(&configuration).unwrap(),
        );
        success(&directory.site(&["--evidence", "complete"]));
        let mut archive = regen_core::evidence::read::Archive::open(std::io::BufReader::new(
            fs::File::open(directory.0.join(".regen/runs/out/regen-evidence.zip"))?,
        ))?;
        let mut index = Vec::new();
        archive.read("manual/regen-site.json", &mut index)?;
        let index: Value = serde_json::from_slice(&index)?;
        let html = fs::read_to_string(directory.0.join("out/manual/en/index.html")).unwrap();
        assert!(html.contains("root value"));
        assert_eq!(hrefs(html.as_bytes()), ["/guide/manual/"]);
        assert!(!directory.0.join("out/manual/offline-packet.json").exists());
        assert_eq!(
            index
                .pointer("/static_inventory/fulfillment")
                .and_then(Value::as_str),
            Some("declared_not_observed")
        );
        let shard = index
            .get("page_reports")
            .and_then(Value::as_array)
            .ok_or("missing page reports")?
            .iter()
            .find(|p| p.get("language").and_then(Value::as_str) == Some("en"))
            .ok_or("missing English record")?;
        let shard_path = shard
            .pointer("/report/destination")
            .and_then(Value::as_str)
            .ok_or("missing shard path")?;
        let mut bytes = Vec::new();
        archive.read(shard_path, &mut bytes)?;
        let page = regen_render::site::page_report::decode(
            &bytes,
            &regen_core::contracts::Limits::bounded(),
        )?;
        let origin = &page["page"]["origins"]["/page/data/message"];
        assert_eq!(origin["basis"], "adapter_declared");
        assert_eq!(origin["span"]["sha256"], sha256(b"Hello original source"));
        assert_eq!(origin["pointer"], Value::Null);
        let source = format!("source-{}=project/original.txt", sha256(b"original.txt"));
        let inspect = || {
            directory.run(&[
                "editor-session",
                "--report-root",
                "out",
                "--report",
                "manual/regen-site.json",
                "--capacity",
                "bounded",
                "--source",
                &source,
            ])
        };
        let selected = inspect();
        assert!(
            selected.status.success(),
            "{}",
            String::from_utf8_lossy(&selected.stderr)
        );
        let catalog = json(&selected);
        let span: regen_render::SourceSpan =
            serde_json::from_value(origin.get("span").ok_or("missing original span")?.clone())?;
        assert_eq!(
            catalog.pointer("/sources/0/id").and_then(Value::as_str),
            Some(span.artifact_id.as_str())
        );
        let source = fs::read(
            directory.0.join(
                catalog
                    .pointer("/sources/0/path")
                    .and_then(Value::as_str)
                    .ok_or("missing source path")?,
            ),
        )?;
        let (start, end) = (span.start, span.end);
        assert_eq!(source.get(start..end), Some(b"Hello".as_slice()));
        let selected_root = Path::new(
            catalog
                .pointer("/report/root")
                .and_then(Value::as_str)
                .ok_or("missing report root")?,
        );
        assert_eq!(fs::read(selected_root.join(shard_path))?, bytes);
        let selected_index = selected_root.join(
            catalog
                .pointer("/report/path")
                .and_then(Value::as_str)
                .ok_or("missing index path")?,
        );
        assert_eq!(
            Some(sha256(&fs::read(&selected_index)?).as_str()),
            catalog.pointer("/report/sha256").and_then(Value::as_str)
        );
        directory.write("out/manual/en/index.html", b"page from another generation");
        assert!(!inspect().status.success());
        success(&directory.site(&[]));
        assert!(!selected_index.exists());
        Ok(())
    }
    #[test]
    fn exact_explicit_trust_selection_is_not_replaced_by_filename_trust() {
        let directory = project();
        let mut configuration = config();
        let mut trusted = vec![String::from("site-configuration")];
        for name in [
            "de.json",
            "en.json",
            "shared.json",
            "home-de.json",
            "home-en.json",
            "page.html",
            "root.json",
        ] {
            trusted.push(format!("source-{}", sha256(name.as_bytes())));
        }
        configuration["trusted_safe_inputs"] = json!(trusted);
        directory.write(
            "project/site.json",
            &serde_json::to_vec(&configuration).unwrap(),
        );
        directory.write("project/home-en.json", br#"{"title":"English","description":"","data":{"message":"<strong>Explicitly trusted</strong>"}}"#);
        directory.write("project/home-de.json", br#"{"title":"Deutsch","description":"","data":{"message":"<strong>Explizit vertraut</strong>"}}"#);
        directory.write("project/page.html", br#"<!doctype html><html><head><title>{{ page.title }}</title></head><body>{{ page.data.message | safe }}</body></html>"#);
        success(&directory.site(&[]));
        let html = fs::read_to_string(directory.0.join("out/manual/en/index.html")).unwrap();
        assert!(html.contains("<strong>Explicitly trusted</strong>"));
        let before = snapshot(&directory.0.join("out"));
        configuration["trusted_safe_inputs"]
            .as_array_mut()
            .unwrap()
            .pop();
        directory.write(
            "project/site.json",
            &serde_json::to_vec(&configuration).unwrap(),
        );
        assert!(!directory.site(&[]).status.success());
        assert_eq!(snapshot(&directory.0.join("out")), before);
    }
    #[cfg(unix)]
    #[test]
    fn symlink_and_undeclared_or_duplicate_controls_never_replace_payloads() {
        let directory = document();
        success(&directory.render(&[]));
        let before = snapshot(&directory.0.join("out"));
        std::os::unix::fs::symlink("input.json", directory.0.join("linked.json")).unwrap();
        let linked = directory.run(&[
            "render",
            "--input",
            "linked.json",
            "--template",
            "page.html",
            "--output",
            "out",
        ]);
        assert!(!linked.status.success());
        assert_eq!(snapshot(&directory.0.join("out")), before);
        let absent = directory.run(&[
            "render",
            "--input",
            "input.json",
            "--template",
            "missing.html",
            "--output",
            "out",
        ]);
        assert!(!absent.status.success());
        assert_eq!(snapshot(&directory.0.join("out")), before);
        for extra in [
            vec!["--source", "part.html=linked.json"],
            vec!["--source", "document.json=input.json"],
            vec!["--source", "document.html=page.html"],
            vec!["--source", "DOCUMENT.HTML=page.html"],
            vec!["--source", "regen-cli-controls/part.html=page.html"],
            vec!["--request", "invalid request"],
            vec!["--unknown", "control"],
            vec![
                "--source",
                "part.html=page.html",
                "--source",
                "part.html=page.html",
            ],
            vec!["--config", "not-a-render-control.json"],
        ] {
            assert!(!directory.render(&extra).status.success());
            assert_eq!(snapshot(&directory.0.join("out")), before);
            assert!(!directory.0.join(".regen-recovery-out.json").exists());
        }
    }
    #[test]
    fn human_render_names_the_actual_installed_location() {
        let directory = document();
        let output = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&directory.0)
            .args([
                "render",
                "--input",
                "input.json",
                "--template",
                "page.html",
                "--output",
                "out",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("out/index.html"));
        assert!(
            fs::read_to_string(directory.0.join("out/index.html"))
                .unwrap()
                .contains("9007199254740993")
        );
    }
}
