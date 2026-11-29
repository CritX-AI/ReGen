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
fn guide_reads_one_record_for_both_editions_and_protects_chapters() {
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
fn site_writes_a_text_page_and_reads_toml_and_yaml_data_deterministically() {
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
    let site = &first["site"];
    let payload = |path: &str| {
        site["payloads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["destination"] == path)
            .cloned()
            .unwrap()
    };
    assert_eq!(
        payload("agents/all.txt")["artifact"]["media_type"],
        "text/plain"
    );
    assert_eq!(payload("index.html")["artifact"]["media_type"], "text/html");
    let route = site["routes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["translation_id"] == "agents")
        .unwrap();
    assert_eq!(
        (route["route"].as_str(), route["media_type"].as_str()),
        (Some("/agents/all.txt"), Some("text/plain"))
    );
    let resource = |name: &str| {
        site["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["logical_name"] == name)
            .cloned()
            .unwrap()
    };
    assert_eq!(
        resource("home.toml")["artifact"]["media_type"],
        "application/toml"
    );
    assert_eq!(
        resource("home.toml")["artifact"]["sha256"],
        regen_core::sha256(HOME)
    );
    assert_eq!(
        resource("shared.yaml")["artifact"]["profile"]["id"],
        "yaml12-core-single-string-keys"
    );
    assert_eq!(
        resource("agents.data")["artifact"]["profile"]["id"],
        "toml11"
    );
    // Built again, here and in a fresh directory: the same bytes.
    let before = snapshot(&directory.0.join("out"));
    success(&directory.site("out"));
    assert_eq!(snapshot(&directory.0.join("out")), before);
    let fresh = project();
    success(&fresh.site("out"));
    assert_eq!(snapshot(&fresh.0.join("out")), before);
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
