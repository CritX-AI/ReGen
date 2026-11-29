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
            "regen.site-capacity.bounded/1"
        );
        let large = success(&directory.render(&["--capacity", "large"]));
        assert_eq!(
            large["convenience"]["capacity"],
            "regen.site-capacity.large/1"
        );
        assert_eq!(
            directory.render(&["--capacity", "huge"]).status.code(),
            Some(2)
        );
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
    fn site_keeps_multilingual_mount_routes_and_exact_opaque_assets() {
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
        let copies = first["site"]["copies"].as_array().unwrap();
        assert!(
            copies
                .iter()
                .any(|row| row["output"]["media_type"] == "text/css")
        );
        assert!(
            copies
                .iter()
                .any(|row| row["output"]["media_type"] == "application/octet-stream")
        );
        verify_receipts(&directory, &first);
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
    }
    #[test]
    fn site_capacity_and_mode_are_explicit_recorded_and_refuse_unknown_names() {
        let directory = project();
        let marker = directory.0.join("out/manual/regen-tailored-build.txt");
        let shards = |directory: &Directory| {
            snapshot(&directory.0.join("out"))
                .keys()
                .filter(|name| name.starts_with("manual/regen-site-pages/"))
                .count()
        };
        let full = success(&directory.site(&[]));
        assert_eq!(full["site"]["format"], "regen.site-report/2");
        assert_eq!(
            full["site"]["generation"]["capacity"],
            "regen.site-capacity.bounded/1"
        );
        assert_eq!(
            full["site"]["generation"]["limits"]["report_bytes"],
            16_777_216
        );
        assert_eq!(
            full["site"]["generation"]["limits"]["memory_bytes"],
            268_435_456
        );
        assert_eq!(full["site"]["generation"]["mode"], "full");
        assert_eq!(full["site"]["generation"]["omitted"], json!([]));
        assert_eq!(full["tailored_build"], Value::Null);
        assert!(!marker.exists());
        let complete = snapshot(&directory.0.join("out"));
        let pages = shards(&directory);
        assert!(pages > 0);
        // Naming the defaults is the same request and the same bytes.
        let explicit = success(&directory.site(&["--capacity", "bounded", "--mode", "full"]));
        assert_eq!(
            full["convenience"]["request_id"],
            explicit["convenience"]["request_id"]
        );
        assert_eq!(snapshot(&directory.0.join("out")), complete);
        let large = success(&directory.site(&["--capacity", "large"]));
        assert_eq!(
            large["site"]["generation"]["capacity"],
            "regen.site-capacity.large/1"
        );
        assert_eq!(
            large["site"]["generation"]["limits"]["report_bytes"],
            67_108_864
        );
        assert_eq!(
            large["site"]["generation"]["limits"]["memory_bytes"],
            1_073_741_824
        );
        assert_ne!(
            full["convenience"]["request_id"],
            large["convenience"]["request_id"]
        );
        verify_receipts(&directory, &large);
        for (mode, omitted, reports) in [
            (
                "dev",
                json!(["page_reports.page.rendering.observations"]),
                pages,
            ),
            ("quick", json!(["page_reports"]), 0),
        ] {
            let value = success(&directory.site(&["--mode", mode]));
            assert_eq!(value["site"]["generation"]["mode"], mode);
            assert_eq!(value["site"]["generation"]["omitted"], omitted);
            assert_eq!(value["tailored_build"]["mode"], mode);
            assert_ne!(
                full["convenience"]["request_id"],
                value["convenience"]["request_id"]
            );
            let notice = fs::read_to_string(&marker).unwrap();
            assert!(notice.starts_with(&format!("ReGen tailored build: mode {mode}\n")));
            assert_eq!(shards(&directory), reports);
            for name in ["manual/index.html", "manual/en/index.html"] {
                let page = fs::read_to_string(directory.0.join("out").join(name)).unwrap();
                let complete = std::str::from_utf8(&complete[name]).unwrap();
                // The same escaped page. Its source binding names this build's own
                // closure, which includes the mode; the trailing statement is added.
                let body = |page: &'_ str| -> String {
                    page.rsplit_once("<!--regen-source-binding/1 ")
                        .unwrap()
                        .0
                        .to_owned()
                };
                // One fixed visible statement is the last element of the body.
                let statement = String::from_utf8(regen_render::site::tailored_banner(
                    regen_core::capacity::GenerationMode::from_name(mode).unwrap(),
                ))
                .unwrap();
                assert_eq!(page.matches(&statement).count(), 1);
                assert!(page.contains(&format!("{statement}</body>")));
                assert!(!complete.contains("data-regen-tailored-build"));
                assert_eq!(body(&page).replacen(&statement, "", 1), body(complete));
                assert!(page.ends_with(&format!(
                    "regen-site.json--><!--regen-tailored-build/1 {mode}-->"
                )));
                assert!(complete.ends_with("regen-site.json-->"));
            }
            verify_receipts(&directory, &value);
            // Human output names the tailored build.
            let human = Command::new(env!("CARGO_BIN_EXE_regen"))
                .args(["site", "--root"])
                .arg(&directory.0)
                .args([
                    "--config",
                    "project/site.json",
                    "--output",
                    "out",
                    "--mode",
                    mode,
                ])
                .output()
                .unwrap();
            assert!(human.status.success());
            assert!(
                String::from_utf8_lossy(&human.stdout)
                    .contains(&format!("Tailored build (--mode {mode})"))
            );
        }
        // A following complete build removes every tailored statement.
        success(&directory.site(&[]));
        assert_eq!(snapshot(&directory.0.join("out")), complete);
        for arguments in [
            ["--capacity", "huge"],
            ["--capacity", "regen.site-capacity.large/1"],
            ["--capacity", "Large"],
            ["--mode", "fast"],
            ["--mode", "Full"],
        ] {
            let output = directory.site(&arguments);
            assert_eq!(output.status.code(), Some(2), "{arguments:?}");
            assert_eq!(super::json(&output)["installation"], "not_attempted");
            assert_eq!(snapshot(&directory.0.join("out")), complete);
        }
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
    #[test]
    fn explicit_deployed_context_static_inventory_and_original_lineage_remain_native() {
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
        let value = success(&directory.site(&[]));
        let html = fs::read_to_string(directory.0.join("out/manual/en/index.html")).unwrap();
        assert!(html.contains("root value"));
        assert_eq!(hrefs(html.as_bytes()), ["/guide/manual/"]);
        assert!(!directory.0.join("out/manual/offline-packet.json").exists());
        assert_eq!(
            value["site"]["static_inventory"]["fulfillment"],
            "declared_not_observed"
        );
        let files = snapshot(&directory.0.join("out"));
        let page = files
            .iter()
            .filter(|(name, _)| name.starts_with("manual/regen-site-pages/"))
            .map(|(_, bytes)| {
                regen_render::site::page_report::decode(
                    bytes,
                    &regen_core::contracts::Limits::bounded(),
                )
                .unwrap()
            })
            .find(|page| page["page"]["language"] == "en")
            .unwrap();
        let origin = &page["page"]["origins"]["/page/data/message"];
        assert_eq!(origin["basis"], "adapter_declared");
        assert_eq!(origin["span"]["sha256"], sha256(b"Hello original source"));
        assert_eq!(origin["pointer"], Value::Null);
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
