// SPDX-License-Identifier: Apache-2.0
//! Preview, the guide's documentation build and its development session keep
//! records only on request, and say what they do.
#![cfg(all(feature = "documentation", feature = "evidence-zip"))]
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-live-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .env_remove("REGEN_EVIDENCE")
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn documentation(directory: &Directory, stage: &str, options: &[&str]) -> Output {
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    fs::create_dir(directory.0.join(stage)).unwrap();
    Command::new(env!("CARGO_BIN_EXE_regen"))
        .env_remove("REGEN_EVIDENCE")
        .arg("documentation")
        .args(options)
        .arg(directory.0.join("source"))
        .arg(directory.0.join("inputs"))
        .arg(directory.0.join(stage))
        .arg(renderer)
        .output()
        .unwrap()
}

fn files(root: &Path) -> Vec<String> {
    fn visit(root: &Path, path: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(root, &path, found);
            } else {
                found.push(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    let mut found = Vec::new();
    visit(root, root, &mut found);
    found.sort();
    found
}

/// A page without the trailing source binding a record-keeping build appends.
fn page_bytes(path: &Path) -> String {
    let page = fs::read_to_string(path).unwrap();
    match page.rsplit_once("<!--regen-source-binding/1 ") {
        Some((before, _)) => before.to_owned(),
        None => page,
    }
}

#[test]
fn standalone_guide_uses_its_public_url_as_the_sitemap_root() -> std::io::Result<()> {
    let directory = Directory::new();
    directory.write(
        "regen.project.json",
        br#"{"format":"regen.project/2","kind":"guide","resources":{},"config":"guide.json",
             "input":null,"template":"text.tera","libraries":{},"output":"public"}"#,
    );
    directory.write("text.tera", b"Plain edition");
    directory.write("README.md", b"# Guidelines\n");
    directory.write("rules.md", b"# Rules\n");
    directory.write(
        "guide.json",
        br#"{"format":"regen.guide-selection/1","public_url":"https://critx.ai/guidelines/",
             "pages":[{"source":"README.md","title":"Guidelines","slug":"","id":"home"},
                      {"source":"rules.md","title":"Rules","slug":"rules","id":"rules"}],
             "supplementary_roots":[],"excluded_components":[]}"#,
    );
    let output = directory.run(&["run", "--root", "."]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let sitemap = fs::read_to_string(directory.0.join("public/sitemap.xml"))?;
    assert!(sitemap.contains("<loc>https://critx.ai/guidelines/</loc>"));
    assert!(sitemap.contains("<loc>https://critx.ai/guidelines/rules/</loc>"));
    assert!(!sitemap.contains("/guide/"));
    Ok(())
}

#[test]
fn project_guide_selects_the_shell_skill_export_when_available()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    copy_from_checkout(&directory.0, "libraries/regen-docs");
    directory.write(
        "regen.project.json",
        br#"{"format":"regen.project/2","kind":"guide","resources":{},"config":"guide.json",
             "input":null,"template":"text.tera","libraries":{"regen-docs":"libraries/regen-docs"},
             "shell":"regen-docs","output":"public"}"#,
    );
    directory.write("text.tera", b"Plain edition");
    directory.write(
        "guide.json",
        br#"{"format":"regen.guide-selection/1","supplementary_roots":[],"excluded_components":[],
             "pages":[{"source":"SKILL.md","title":"Build","slug":"","id":"home","description":"Page copy"}]}"#,
    );
    directory.write(
        "SKILL.md",
        b"---\nname: build\ndescription: Skill copy\n---\n\n# Build\n\n## Steps\n",
    );
    let manifest = directory.0.join("libraries/regen-docs/library.json");
    for exported in [true, false] {
        if !exported {
            let mut library: Value = serde_json::from_slice(&fs::read(&manifest)?)?;
            library
                .pointer_mut("/components/reader/templates")
                .and_then(Value::as_object_mut)
                .ok_or("templates")?
                .remove("skill.html")
                .ok_or("skill export")?;
            fs::write(&manifest, serde_json::to_vec(&library)?)?;
        }
        let output = directory.run(&["run", "--root", "."]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let html = fs::read_to_string(directory.0.join("public/index.html"))?;
        assert!(html.contains(r#"<meta name="description" content="Page copy">"#));
        assert_eq!(html.contains(">Agent skill</span>"), exported);
        assert_eq!(html.contains(">Skill copy</p>"), exported);
        assert!(html.contains(r#"<h2 id="steps">Steps</h2>"#));
        assert!(!html.contains("name: build"));
    }
    Ok(())
}

#[test]
fn documentation_builds_pages_only_unless_records_are_requested() {
    let directory = Directory::new();
    directory.write(
        "source/README.md",
        b"# Guide\n\nA page of the guide.\n\n## Section\n\nMore text.\n",
    );
    directory.write(
        "inputs/pages.json",
        br#"[{"source":"README.md","title":"Guide","slug":"","id":"guide"}]"#,
    );
    let plain = documentation(&directory, "plain", &[]);
    assert!(
        plain.status.success(),
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    let built = files(&directory.0.join("plain"));
    assert!(built.contains(&"guide/index.html".to_owned()));
    for record in built.iter() {
        assert!(
            !(record.ends_with("regen-site.json")
                || record.contains("regen-site-pages/")
                || record.ends_with("offline-packet.json")
                || record == "adapter.json"
                || record.starts_with("native-inputs/")),
            "{record} is a record"
        );
    }
    let complete = documentation(&directory, "complete", &["--evidence", "complete"]);
    assert!(
        complete.status.success(),
        "{}",
        String::from_utf8_lossy(&complete.stderr)
    );
    let recorded = files(&directory.0.join("complete"));
    assert!(!recorded.contains(&"native-inputs/skill.html.txt".to_owned()));
    for record in [
        "guide/regen-site.json",
        "adapter.json",
        "native-inputs/site.json",
    ] {
        assert!(recorded.contains(&record.to_owned()), "{record}");
    }
    // The same pages either way; only the records are added.
    for page in built.iter().filter(|path| path.ends_with(".html")) {
        assert_eq!(
            page_bytes(&directory.0.join("plain").join(page)),
            page_bytes(&directory.0.join("complete").join(page)),
            "{page}"
        );
    }
    assert!(built.iter().all(|path| recorded.contains(path)));
}

#[test]
fn documentation_refuses_removed_modes_and_a_summary_with_their_replacement() {
    let directory = Directory::new();
    directory.write("source/README.md", b"# Guide\n");
    directory.write(
        "inputs/pages.json",
        br#"[{"source":"README.md","title":"Guide","slug":"","id":"guide"}]"#,
    );
    for (index, (options, expected)) in [
        (
            vec!["--mode", "quick"],
            "--mode quick was removed; use --evidence none",
        ),
        (
            vec!["--mode", "dev"],
            "--mode dev was removed; use --evidence complete",
        ),
        (
            vec!["--mode", "full"],
            "--mode full was removed; use --evidence complete",
        ),
        (
            vec!["--evidence", "summary"],
            "keep complete records or none",
        ),
        (
            vec!["--evidence", "every"],
            "is not a level; choose none or complete",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let stage = format!("refused-{index}");
        let output = documentation(&directory, &stage, &options);
        assert_eq!(output.status.code(), Some(2), "{options:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(expected), "{options:?}: {stderr}");
        assert_eq!(fs::read_dir(directory.0.join(&stage)).unwrap().count(), 0);
    }
}

#[test]
fn preview_refuses_removed_mode_without_suggesting_evidence() {
    let directory = Directory::new();
    let output = directory.run(&["preview", "--mode", "dev"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains(
            "removed_option: remove --mode from preview; preview does not produce a record"
        ),
        "{stderr}"
    );
    assert!(!stderr.contains("--evidence"), "{stderr}");
}

struct Preview {
    child: Child,
    stdout: Receiver<String>,
    stderr: Receiver<String>,
}
impl Preview {
    fn start(directory: &Directory) -> Result<Self, Box<dyn std::error::Error>> {
        Self::launch(directory, &["preview", "--root", "project"])
    }
    fn launch(directory: &Directory, args: &[&str]) -> Result<Self, Box<dyn std::error::Error>> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&directory.0)
            .env_remove("REGEN_EVIDENCE")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let lines = |stream: Box<dyn Read + Send>| {
            let (send, receive) = mpsc::channel();
            std::thread::spawn(move || {
                for line in BufReader::new(stream).lines() {
                    let Ok(line) = line else { break };
                    if send.send(line).is_err() {
                        break;
                    }
                }
            });
            receive
        };
        let stdout = lines(Box::new(child.stdout.take().ok_or("preview stdout")?));
        let stderr = lines(Box::new(child.stderr.take().ok_or("preview stderr")?));
        Ok(Self {
            child,
            stdout,
            stderr,
        })
    }
    fn until(lines: &Receiver<String>, what: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let line = lines
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|_| panic!("no line containing {what:?}"));
            if line.contains(what) {
                return line;
            }
        }
    }

    fn stop(&mut self) {
        let _ = self
            .child
            .stdin
            .take()
            .map(|mut stdin| stdin.write_all(b"\n"));
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.stop();
    }
}

fn get(address: SocketAddr, path: &str) -> (String, Vec<u8>) {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    (
        String::from_utf8_lossy(&response[..split]).into_owned(),
        response[split + 4..].to_vec(),
    )
}

#[cfg(target_os = "linux")]
#[test]
fn readiness_output_failure_stops_inspection_and_development() -> std::io::Result<()> {
    let dir = Directory::new();
    let page = b"<h1>Home</h1>";
    dir.write("index.html", page);
    let inventory = serde_json::json!({
        "format":"consumer-byte-layout/1", "entrypoints":{"home":"index.html"},
        "files":{"index.html":{"bytes":page.len(),"sha256":regen_core::sha256(page)}}
    });
    dir.write("inventory.json", inventory.to_string().as_bytes());
    dir.write("source/README.md", b"# Home\n");
    dir.write(
        "inputs/pages.json",
        br#"[{"source":"README.md","title":"Home","slug":"","id":"home"}]"#,
    );
    let mut inspect = Command::new(env!("CARGO_BIN_EXE_regen"));
    inspect.args([
        "inspect",
        "--root",
        ".",
        "--inventory",
        "inventory.json",
        "--layout",
        "byte-inventory",
    ]);
    let mut dev = Command::new(env!("CARGO_BIN_EXE_regen"));
    dev.args([
        "docs-dev",
        "--source-root",
        "source",
        "--inputs-root",
        "inputs",
        "--output",
        "preview",
        "--resource-root",
    ])
    .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    for command in [&mut inspect, &mut dev] {
        let out = command
            .current_dir(&dir.0)
            .args(["--session", "ready", "--json"])
            .stdout(fs::File::options().write(true).open("/dev/full")?)
            .output()?;
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(7), "{stderr}");
        assert_eq!(stderr.matches("regen: stdout:").count(), 1, "{stderr}");
        assert!(
            stderr.contains("service readiness:") && stderr.contains("check stdout"),
            "{stderr}"
        );
        assert!(
            stderr.contains(&std::io::Error::from_raw_os_error(28).to_string()),
            "{stderr}"
        );
    }
    Ok(())
}

#[test]
fn preview_size_refusal_is_one_event_not_a_second_stderr_report()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    assert!(
        directory
            .run(&["init", "--kind", "site", "--output", "project"])
            .status
            .success()
    );
    directory.write(
        "project/home.json",
        format!("{}{}", "[".repeat(66), "]".repeat(66)).as_bytes(),
    );
    let out = directory.run(&["preview", "--root", "project", "--ticks", "1", "--json"]);
    let stderr = std::str::from_utf8(&out.stderr)?;
    assert!(
        !stderr.contains("build failed") && !stderr.contains("limit_exceeded"),
        "{stderr}"
    );
    let events = std::str::from_utf8(&out.stdout)?
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?;
    let failures = events
        .iter()
        .filter(|v| v.get("event") == Some(&Value::from("watch_failure")))
        .collect::<Vec<_>>();
    assert_eq!(out.status.code(), Some(5), "{events:?}");
    assert_eq!(failures.len(), 1);
    let failure = failures.first().ok_or("missing failure")?;
    assert_eq!(
        failure.get("disposition").and_then(Value::as_str),
        Some("limit_exceeded")
    );
    assert_eq!(
        failure
            .to_string()
            .matches("https://regen.critx.ai/guide/workload-size/")
            .count(),
        1
    );
    Ok(())
}

#[test]
fn preview_captures_the_site_config_even_when_it_is_also_a_download()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    assert!(
        directory
            .run(&["init", "--kind", "site", "--output", "project"])
            .status
            .success()
    );
    let path = directory.0.join("project/site.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&path)?)?;
    config["files"] = serde_json::json!([{"resource":"site.json","destination":"download.json"},{"resource":"copy.json","destination":"home-copy.json"}]);
    let project = directory.0.join("project/regen.project.json");
    let mut settings: Value = serde_json::from_slice(&fs::read(&project)?)?;
    settings["resources"]["copy.json"] = Value::from("home.json");
    fs::write(&project, serde_json::to_vec(&settings)?)?;
    fs::write(&path, serde_json::to_vec(&config)?)?;
    let output = directory.run(&["preview", "--root", "project", "--ticks", "1"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read(directory.0.join("project/public/current/download.json"))?,
        fs::read(path)?
    );
    assert_eq!(
        fs::read(directory.0.join("project/public/current/home-copy.json"))?,
        fs::read(directory.0.join("project/home.json"))?
    );
    settings["output"] = Value::from(".regen/private");
    fs::write(&project, serde_json::to_vec(&settings)?)?;
    let output = directory.run(&["preview", "--root", "project", "--ticks", "1"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("outside .regen"));
    assert!(!directory.0.join("project/.regen/private").exists());
    Ok(())
}

#[test]
fn preview_keeps_uncompacted_html_css_and_js_and_says_so_once()
-> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;

    let directory = Directory::new();
    let init = directory.run(&["init", "--kind", "site", "--output", "project"]);
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );
    let config_path = directory.0.join("project/site.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&config_path)?)?;
    let fields = config.as_object_mut().ok_or("missing site configuration")?;
    fields.insert(
        "minify".into(),
        json!({"html": true, "css": true, "js": true}),
    );
    fields.insert(
        "assets".into(),
        json!([
            {"resource":"paper.css","destination":"assets/paper.css"},
            {"resource":"notes.js","destination":"assets/notes.js"}
        ]),
    );
    fs::write(config_path, serde_json::to_vec(&config)?)?;
    let css: &[u8] = b"/* A stylesheet comment */\np { color: red; }\n";
    let js: &[u8] = b"/* A script comment */\nconst x = 1;\n";
    let template = |heading: &str| {
        format!(
            "<!doctype html><title>Preview</title><!-- Editing note --><p>{heading}   {{{{ page.title }}}}</p>"
        )
    };
    directory.write(
        "project/home.json",
        br#"{"title":"Home","description":"First page","data":{}}"#,
    );
    directory.write("project/paper.css", css);
    directory.write("project/notes.js", js);
    directory.write("project/page.html", template("First").as_bytes());

    let mut preview = Preview::start(&directory)?;
    let line = Preview::until(&preview.stdout, "Preview http://");
    let address = line
        .split_whitespace()
        .find_map(|word| word.strip_prefix("http://"))
        .ok_or("missing preview address")?
        .trim_end_matches('/')
        .parse()?;
    let current = || -> Result<(String, Vec<u8>), Box<dyn std::error::Error>> {
        let (head, bytes) = get(address, "/__regen/status.json");
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        let status: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(
            status.get("diagnostic").and_then(Value::as_str),
            Some("installed_without_compaction")
        );
        let entry = status
            .pointer("/last_installed/entry")
            .and_then(Value::as_str)
            .ok_or("missing installed page")?;
        let (head, page) = get(address, entry);
        assert!(head.starts_with("HTTP/1.1 200"), "{entry}: {head}");
        Ok((entry.to_owned(), page))
    };
    let (first, page) = current()?;
    assert!(std::str::from_utf8(&page)?.contains("<!-- Editing note --><p>First   Home</p>"));
    let (generation, _) = first.rsplit_once('/').ok_or("missing preview generation")?;
    for (name, original) in [("paper.css", css), ("notes.js", js)] {
        let (head, served) = get(address, &format!("{generation}/assets/{name}"));
        assert!(head.starts_with("HTTP/1.1 200"), "{name}: {head}");
        assert_eq!(served, original);
    }

    directory.write("project/page.html", template("Second").as_bytes());
    Preview::until(&preview.stdout, "Preview http://");
    let (next, page) = current()?;
    assert_ne!(first, next);
    assert!(std::str::from_utf8(&page)?.contains("<!-- Editing note --><p>Second   Home</p>"));
    preview.stop();
    let notices = preview
        .stderr
        .iter()
        .filter(|line| {
            line.contains("warning: Preview does not compact HTML, CSS or JavaScript.")
                && line.contains("regen run")
        })
        .count();
    assert_eq!(notices, 1);
    Ok(())
}

#[test]
fn preview_names_the_cause_of_a_broken_save_keeps_the_last_good_site_and_serves_no_record()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    let init = directory.run(&["init", "--kind", "site", "--output", "project"]);
    assert!(init.status.success());
    // A complete record of an earlier build sits under the project's .regen.
    let recorded = directory.run(&["run", "--root", "project", "--evidence", "complete"]);
    assert!(
        recorded.status.success(),
        "{}",
        String::from_utf8_lossy(&recorded.stderr)
    );
    let record = fs::read(
        directory
            .0
            .join("project/.regen/runs/public/regen-evidence.zip"),
    )
    .unwrap();
    let preview = Preview::start(&directory)?;
    let line = Preview::until(&preview.stdout, "Preview http://");
    let url = line
        .split_whitespace()
        .find(|word| word.starts_with("http://"))
        .unwrap();
    let address: SocketAddr = url
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .parse()
        .unwrap();
    let (head, body) = get(address, "/__regen/status.json");
    assert!(head.starts_with("HTTP/1.1 200"));
    let status: Value = serde_json::from_slice(&body).unwrap();
    let first = status["last_installed"]["build_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let entry = status["last_installed"]["entry"]
        .as_str()
        .unwrap()
        .to_owned();
    let (_, good) = get(address, &entry);
    for prefix in [String::new(), format!("/g/{first}")] {
        for path in [
            "/.regen/runs/public/regen-evidence.zip",
            "/.regen/runs/public/regen-run.lock",
            "/regen-site.json",
        ] {
            let (head, body) = get(address, &format!("{prefix}{path}"));
            assert!(head.starts_with("HTTP/1.1 404"), "{prefix}{path}: {head}");
            assert_ne!(body, record);
        }
    }
    // A broken save: its cause on standard error, the last good site served.
    fs::write(
        directory.0.join("project/home.json"),
        b"{\"title\":\"Home\",\"data\":",
    )
    .unwrap();
    let cause = Preview::until(&preview.stderr, "regen: build failed:");
    assert!(cause.contains("home.json"), "{cause}");
    let stale = Preview::until(&preview.stdout, "Keeping the last good site at http://");
    assert!(stale.contains(&address.to_string()), "{stale}");
    let (head, retained) = get(address, &entry);
    assert!(head.starts_with("HTTP/1.1 200"));
    assert_eq!(retained, good);
    // The next good save replaces it.
    directory.write("project/home.json", br#"{"title":"Preview","description":"Corrected","data":{"heading":"Keep a better record.","sections":[]}}"#);
    Preview::until(&preview.stdout, "Preview http://");
    let (_, body) = get(address, "/__regen/status.json");
    let status: Value = serde_json::from_slice(&body).unwrap();
    let next = status["last_installed"]["entry"].as_str().unwrap();
    assert_ne!(next, entry);
    let (_, page) = get(address, next);
    assert!(String::from_utf8_lossy(&page).contains("Keep a better record."));
    Ok(())
}

#[test]
fn source_inspection_of_a_site_without_its_record_names_the_build_that_makes_it() {
    let directory = Directory::new();
    let init = directory.run(&["init", "--kind", "site", "--output", "project"]);
    assert!(init.status.success());
    let plain = directory.run(&["run", "--root", "project"]);
    assert!(plain.status.success());
    let refused = directory.run(&[
        "editor-session",
        "--root",
        "project",
        "--report-root",
        "public",
        "--report",
        "regen-site.json",
        "--json",
    ]);
    assert!(!refused.status.success());
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&refused.stdout),
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(
        said.contains("--evidence complete") && said.contains("regen run --root"),
        "{said}"
    );
    // The plain build keeps its private input index, never a run record.
    assert!(!directory.0.join("project/.regen/runs").exists());
}

/// Copy every file below `relative` (a file or a directory) of the checkout into `root`.
fn copy_from_checkout(root: &Path, relative: &str) {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let mut pending = vec![checkout.join(relative)];
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            pending.extend(
                fs::read_dir(&path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
        } else {
            let target = root.join(path.strip_prefix(checkout).unwrap());
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(&path, target).unwrap();
        }
    }
}

#[test]
fn the_guide_landing_links_only_what_its_build_installed() -> Result<(), Box<dyn std::error::Error>>
{
    // A source root that is also the renderer root, so the branded landing is
    // rendered: the shell and producer sources of this checkout, a home page
    // with the deployment showcase and the pages the landing links.
    let directory = Directory::new();
    let source = directory.0.join("source");
    for relative in [
        "examples/site",
        "examples/documentation",
        "libraries/regen-docs",
        "regen.project.json",
        "docs/guide-navigation.json",
        "assets/brand",
        "crates/regen-render/src",
        "crates/regen-render/contracts",
        "crates/regen-cli/starters/shared",
        "crates/regen-cli/src/documentation_deployment.rs",
        "crates/regen-cli/src/documentation_requirements.rs",
        "crates/regen-cli/src/documentation_showcase_views.rs",
        "crates/regen-cli/src/documentation_launch.rs",
        "crates/regen-formats/src/workload.rs",
        "crates/regen-cli/src/format_cli.rs",
        "crates/regen-cli/src/documentation_landing.rs",
    ] {
        copy_from_checkout(&source, relative);
    }
    directory.write(
        "source/README.md",
        b"# ReGen\n\nThe review:\n\n```regen-showcase\n{\"producer\":\"deployment-review\"}\n```\n",
    );
    let mut pages =
        vec![serde_json::json!({"source":"README.md","title":"ReGen","slug":"","id":"home"})];
    for slug in [
        "start",
        "diagrams",
        "site",
        "edit-from-browser",
        "license",
        "model",
        "trace",
        "verify",
        "formats",
        "adapters",
    ] {
        let sections = if slug == "verify" {
            "\n## Leave values out on purpose\n\n## Keep a verdict\n"
        } else {
            ""
        };
        directory.write(
            &format!("source/{slug}.md"),
            format!("# {slug}\n\nA page.\n{sections}").as_bytes(),
        );
        pages.push(
            serde_json::json!({"source":format!("{slug}.md"),"title":slug,"slug":slug,"id":slug}),
        );
    }
    directory.write("inputs/pages.json", &serde_json::to_vec(&pages).unwrap());
    for (stage, options) in [
        ("plain", vec![]),
        ("complete", vec!["--evidence", "complete"]),
    ] {
        fs::create_dir(directory.0.join(stage)).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_regen"))
            .env_remove("REGEN_EVIDENCE")
            .arg("documentation")
            .args(&options)
            .arg(&source)
            .arg(directory.0.join("inputs"))
            .arg(directory.0.join(stage))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{stage}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let built = files(&directory.0.join(stage));
        let landing = fs::read_to_string(directory.0.join(stage).join("index.html")).unwrap();
        let (header, _) = landing
            .split_once(r#"<header data-rgs-part="header">"#)
            .and_then(|(_, intro)| intro.split_once("</header>"))
            .ok_or("missing showcase header")?;
        assert!(header.contains(r#"id="station-readings""#));
        assert!(!header.contains("guide/assets/showcase/"));
        let report = "guide/assets/showcase/deployment-review/regulated-guide.html";
        assert!(landing.contains(&format!("href=\"{report}\" download")));
        let html = fs::read_to_string(directory.0.join(stage).join(report))?;
        for term in [
            "Station readings",
            "<table>",
            "PostgreSQL integration",
            "REQ-01",
            "REQ-02",
            "REQ-03",
            "REQ-04",
            "REQ-05",
            "REQ-06",
        ] {
            assert!(html.contains(term), "{stage}: missing {term}");
        }
        let recorded = stage == "complete";
        for record in ["guide/regen-site.json", "regen-site.json", "adapter.json"] {
            assert_eq!(
                built.contains(&record.to_owned()),
                recorded,
                "{stage}: {record}"
            );
            assert_eq!(
                landing.contains(&format!("href=\"{record}\"")),
                recorded,
                "{stage}: link to {record}"
            );
        }
    }
    check_landing_attachment(&directory)
}

// The two sites both call their entry index.html. An editor needs the root
// site's own native report, while the browser must see neither report.
fn check_landing_attachment(directory: &Directory) -> Result<(), Box<dyn std::error::Error>> {
    let preview = Preview::launch(
        directory,
        &[
            "docs-dev",
            "--source-root",
            "source",
            "--inputs-root",
            "inputs",
            "--output",
            "live",
            "--session",
            "edit",
            "--evidence",
            "complete",
        ],
    )?;
    let ready: Value =
        serde_json::from_str(&Preview::until(&preview.stdout, "regen.service-ready/1"))?;
    let address: SocketAddr = ready
        .get("url")
        .and_then(Value::as_str)
        .and_then(|s| s.strip_prefix("http://"))
        .ok_or("preview URL")?
        .trim_end_matches('/')
        .parse()?;
    let primary: Value = serde_json::from_slice(&fs::read(
        ready
            .get("editor_session")
            .and_then(Value::as_str)
            .ok_or("editor attachment")?,
    )?)?;
    let generation = primary
        .get("generation")
        .and_then(Value::as_str)
        .ok_or("generation")?;
    let root = directory.0.join("live/generations").join(generation);
    let companion = "native-inputs/landing/editor-session.json";
    let landing: Value = serde_json::from_slice(&fs::read(root.join(companion))?)?;
    assert_eq!(
        landing.get("site_id").and_then(Value::as_str),
        Some("regen-documentation-landing")
    );
    assert_eq!(landing.get("generation"), primary.get("generation"));
    assert_eq!(landing.get("source_roots"), primary.get("source_roots"));
    assert_eq!(
        landing.pointer("/report/sha256"),
        Some(&serde_json::json!(regen_core::sha256(&fs::read(
            root.join("regen-site.json")
        )?)))
    );
    assert_ne!(
        landing.pointer("/report/sha256"),
        primary.pointer("/report/sha256")
    );
    let origins = "native-inputs/landing/showcase-sources.json";
    let trace: Value = serde_json::from_slice(&fs::read(root.join(origins))?)?;
    assert_eq!(
        trace.get("catalog_sha256").and_then(Value::as_str),
        Some(regen_core::sha256(&fs::read(root.join(companion))?).as_str())
    );
    for input in [
        "examples/documentation/showcase/local-pod.json",
        "examples/documentation/showcase/local-schema.sqlite.sql",
        "examples/documentation/showcase/service-guide.md",
        "examples/documentation/showcase/regulated.rst",
        "examples/documentation/showcase/deployment-review.json",
        "crates/regen-cli/src/documentation_deployment.rs",
        "crates/regen-cli/src/documentation_requirements.rs",
        "crates/regen-cli/src/documentation_showcase_views.rs",
        "crates/regen-cli/src/documentation_launch.rs",
        "crates/regen-formats/src/workload.rs",
        "crates/regen-render/src/showcase.rs",
    ] {
        let digest = regen_core::sha256(&fs::read(directory.0.join("source").join(input))?);
        assert_eq!(
            trace
                .get("files")
                .and_then(|files| files.get(input))
                .and_then(Value::as_str),
            Some(digest.as_str())
        );
    }
    let template = landing.pointer("/sources/0").ok_or("landing template")?;
    let path = "libraries/regen-docs/templates/landing.html";
    assert_eq!(template.get("path").and_then(Value::as_str), Some(path));
    assert_eq!(
        template.get("sha256"),
        Some(&serde_json::json!(regen_core::sha256(&fs::read(
            directory.0.join("source").join(path)
        )?)))
    );
    assert!(
        primary
            .get("sources")
            .and_then(Value::as_array)
            .is_some_and(|s| s.contains(template))
    );
    let (head, page) = get(address, &format!("/g/{generation}/index.html"));
    assert!(head.starts_with("HTTP/1.1 200"));
    let text = std::str::from_utf8(&page)?;
    for private in [
        companion,
        origins,
        "regen-site.json",
        "guide/regen-site.json",
        "adapter.json",
    ] {
        assert!(!text.contains(&format!("href=\"{private}\"")));
        assert!(
            get(address, &format!("/g/{generation}/{private}"))
                .0
                .starts_with("HTTP/1.1 404")
        );
    }
    Ok(())
}

#[test]
fn preview_serves_more_than_eight_mib_of_generated_html_matching_run()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    let init = directory.run(&["init", "--kind", "site", "--output", "project"]);
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );
    let path = directory.0.join("project/site.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&path)?)?;
    *config.get_mut("pages").ok_or("no starter pages")? = Value::Array(
        (0..32)
            .map(|i| {
                let id = format!("page-{i}");
                let slug = if i == 0 { "" } else { id.as_str() };
                serde_json::json!({
                    "language": "en", "translation_id": id, "slug": slug,
                    "template": "page.html", "data": "home.json"
                })
            })
            .collect(),
    );
    fs::write(path, serde_json::to_vec(&config)?)?;
    directory.write(
        "project/page.html",
        format!(
            "<!doctype html><html lang=\"en\"><head><title>{{{{ page.title }}}}</title></head><body><main><p>{}</p></main></body></html>",
            "x".repeat(290_000)
        )
        .as_bytes(),
    );
    let run = directory.run(&["run", "--root", "project"]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let root = directory.0.join("project/public");
    // Enumerate the run output before preview installs its own current/ tree.
    let pages = files(&root);

    let preview = Preview::start(&directory)?;
    Preview::until(&preview.stdout, "Watching selected sources.");
    let line = preview.stdout.recv_timeout(Duration::from_secs(60))?;
    assert!(line.starts_with("Preview http://"), "{line}");
    let address: SocketAddr = line
        .split_whitespace()
        .find_map(|word| word.strip_prefix("http://"))
        .ok_or("no preview address")?
        .trim_end_matches('/')
        .parse()?;
    let (_, body) = get(address, "/__regen/status.json");
    let status: Value = serde_json::from_slice(&body)?;
    let build = status
        .get("last_installed")
        .and_then(|installed| installed.get("build_id"))
        .and_then(Value::as_str)
        .ok_or("no preview generation")?;
    let mut served = 0;
    for page in pages.iter().filter(|path| path.ends_with(".html")) {
        let (head, body) = get(address, &format!("/g/{build}/{page}"));
        assert!(head.starts_with("HTTP/1.1 200"), "{page}: {head}");
        assert!(
            body == fs::read(root.join(page))?,
            "{page} differs from run"
        );
        served += body.len() as u64;
    }
    assert!(
        served > regen_dev::MAX_GENERATION_BYTES,
        "served {served} HTML bytes"
    );
    Ok(())
}

#[test]
fn preview_serves_a_copied_file_above_every_parse_bound_from_its_installation()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    let init = directory.run(&["init", "--kind", "site", "--output", "project"]);
    assert!(init.status.success());
    // Larger than the resident executable and the rest of the preview together,
    // even with the native stylesheet compiler in an unoptimized binary.
    let movie: Vec<u8> = (0..80 * 1024 * 1024 + 17u32)
        .map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    directory.write("project/movie.mp4", &movie);
    let path = directory.0.join("project/site.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    config["assets"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"resource":"movie.mp4","destination":"assets/movie.mp4"}));
    fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
    let preview = Preview::start(&directory)?;
    let line = Preview::until(&preview.stdout, "Preview http://");
    let address: SocketAddr = line
        .split_whitespace()
        .find(|word| word.starts_with("http://"))
        .unwrap()
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .parse()
        .unwrap();
    let generation = |address| {
        let (_, body) = get(address, "/__regen/status.json");
        let status: Value = serde_json::from_slice(&body).unwrap();
        status["last_installed"]["build_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let first = generation(address);
    let (head, body) = get(address, &format!("/g/{first}/assets/movie.mp4"));
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(head.to_ascii_lowercase().contains("accept-ranges: bytes"));
    assert_eq!(body.len(), movie.len());
    assert!(body == movie, "the served bytes are the asset's");
    // A browser seeking in the video asks for one range.
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    write!(
        stream,
        "GET /g/{first}/assets/movie.mp4 HTTP/1.1\r\nHost: {address}\r\nRange: bytes=1000-1009\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut ranged = Vec::new();
    stream.read_to_end(&mut ranged).unwrap();
    let split = ranged.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    assert!(ranged.starts_with(b"HTTP/1.1 206"));
    assert_eq!(&ranged[split + 4..], &movie[1000..1010]);
    // A page edit installs a new version and keeps the same installed copy.
    let installed = directory.0.join("project/public/current/assets/movie.mp4");
    #[cfg(unix)]
    let inode = {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(&installed).unwrap().ino()
    };
    directory.write("project/home.json", br#"{"title":"Preview","description":"Edited","data":{"heading":"Keep a moving record.","sections":[]}}"#);
    let deadline = Instant::now() + Duration::from_secs(60);
    while generation(address) == first {
        assert!(Instant::now() < deadline, "no new version");
        std::thread::sleep(Duration::from_millis(20));
    }
    let next = generation(address);
    let (_, page) = get(address, &format!("/g/{next}/index.html"));
    assert!(String::from_utf8_lossy(&page).contains("Keep a moving record."));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(fs::metadata(&installed).unwrap().ino(), inode);
    }
    let (head, body) = get(address, &format!("/g/{next}/assets/movie.mp4"));
    assert!(head.starts_with("HTTP/1.1 200"));
    assert_eq!(body.len(), movie.len());
    // The preview never held the asset: its peak memory stays below its size.
    #[cfg(target_os = "linux")]
    {
        let status = fs::read_to_string(format!("/proc/{}/status", preview.child.id())).unwrap();
        let peak: u64 = status
            .lines()
            .find_map(|line| line.strip_prefix("VmHWM:"))
            .and_then(|value| value.split_whitespace().next())
            .and_then(|value| value.parse().ok())
            .unwrap();
        assert!(peak * 1024 < movie.len() as u64, "preview peak {peak} KiB");
    }
    Ok(())
}

#[test]
fn run_and_preview_coexist_without_copy_locks() -> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    let init = directory.run(&["init", "--kind", "site", "--output", "project"]);
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );
    let project = directory.0.join("project");

    // First run `regen run` (output = "public"), then `regen preview` (output = "public/current"),
    // then `regen run` again in the same project root.
    let first_run = directory.run(&["run", "--root", "project"]);
    assert!(
        first_run.status.success(),
        "{}",
        String::from_utf8_lossy(&first_run.stderr)
    );
    assert!(
        !project
            .join(".regen/locks/copies/public/.copies.lock")
            .exists()
    );
    assert!(!project.join(".regen-stage-public.copies.lock").exists());

    let preview = Preview::start(&directory)?;
    let line = Preview::until(&preview.stdout, "Preview http://");
    let address: SocketAddr = line
        .split_whitespace()
        .find(|word| word.starts_with("http://"))
        .ok_or("missing preview URL")?
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .parse()?;
    let (head, _) = get(address, "/__regen/status.json");
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    drop(preview);

    assert!(
        !project
            .join(".regen/locks/copies/public/current/.copies.lock")
            .exists()
    );
    assert!(!project.join(".regen-stage-public.copies.lock").exists());
    assert!(
        !project
            .join("public/.regen-stage-current.copies.lock")
            .exists()
    );

    let second_run = directory.run(&["run", "--root", "project"]);
    assert!(
        second_run.status.success(),
        "{}",
        String::from_utf8_lossy(&second_run.stderr)
    );
    for entry in fs::read_dir(&project)? {
        let name = entry?.file_name();
        assert!(
            !name.to_string_lossy().ends_with(".copies.lock"),
            "unexpected lock file in project root: {name:?}"
        );
    }
    for entry in fs::read_dir(project.join("public"))? {
        let name = entry?.file_name();
        assert!(
            !name.to_string_lossy().ends_with(".copies.lock"),
            "unexpected lock file inside public/: {name:?}"
        );
    }
    Ok(())
}
