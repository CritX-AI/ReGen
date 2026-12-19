// SPDX-License-Identifier: Apache-2.0
//! `--memo-cache` through the CLI router: an unchanged `build` reuses its
//! node and rewrites no installed file, a changed input recreates it, the
//! documentation guide and the branded landing are reused from their memo, a
//! tampered landing entry is recreated without writing outside the stage, the
//! memo must be disjoint from the stage and the input roots, and every
//! incremental result equals a cold build in a fresh directory byte for byte.
#![cfg(feature = "documentation")]
use crate::testing::in_process::InProcess;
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
            "regen-incremental-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// Every regular file below `root`, by relative path.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    files
}
#[cfg(feature = "documentation")]
fn documentation(directory: &Directory, stage: &str, memo: Option<&Path>) -> Option<Value> {
    let output = documentation_output(directory, stage, memo).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    (!output.stdout.is_empty()).then(|| serde_json::from_slice(&output.stdout).unwrap())
}
#[cfg(feature = "documentation")]
fn documentation_output(
    directory: &Directory,
    stage: &str,
    memo: Option<&Path>,
) -> std::io::Result<Output> {
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    fs::create_dir(directory.0.join(stage))?;
    let mut command = Command::new(crate::testing::binary());
    // These cases read the guide's records, kept only on request.
    command.args(["documentation", "--evidence", "complete"]);
    if let Some(memo) = memo {
        command.arg("--memo-cache").arg(memo);
    }
    command
        .arg(directory.0.join("source"))
        .arg(directory.0.join("inputs"))
        .arg(directory.0.join(stage))
        .arg(renderer)
        .invoke()
}
#[cfg(feature = "documentation")]
fn documentation_fixture(readme: &str) -> Directory {
    let directory = Directory::new();
    directory.write("source/README.md", readme.as_bytes());
    directory.write(
        "source/media/figure.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#,
    );
    directory.write(
        "inputs/pages.json",
        br#"[{"source":"README.md","title":"Guide","slug":"","id":"guide"}]"#,
    );
    directory
}

#[cfg(feature = "documentation")]
#[test]
fn documentation_email_autolink_preserves_missing_link_errors() -> std::io::Result<()> {
    let directory = documentation_fixture("# Guide\n\nWrite to <name@example.com>.\n");
    documentation(&directory, "built", None);
    let page = fs::read_to_string(directory.0.join("built/guide/index.html"))?;
    assert!(page.contains(r#"<a href="mailto:name@example.com">name@example.com</a>"#));
    assert_eq!(page.matches("mailto:").count(), 1);

    directory.write("source/README.md", b"# Guide\n\n[Missing](missing.md)\n");
    let output = documentation_output(&directory, "refused", None)?;
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).trim_end(),
        "regen: docs_link: documentation Markdown README.md: README.md:3: unresolved link `missing.md`; link to the source file, not the generated page. The file is missing; set \"missing_links\": \"placeholder\" in the guide selection to build an incomplete guide that names it."
    );
    assert_eq!(fs::read_dir(directory.0.join("refused"))?.count(), 0);
    Ok(())
}

#[cfg(feature = "documentation")]
#[test]
fn documentation_rewrites_locate_each_missing_target() -> Result<(), Box<dyn std::error::Error>> {
    let directory = documentation_fixture(
        "# Guide\n\n![Side view](img/side.jpg)\n\n[Parts](manual.pdf) and [list](manual.pdf)\n",
    );
    directory.write(
        "inputs/guide-settings.json",
        br#"{"format":"regen.guide-settings/1","missing_links":"placeholder"}"#,
    );
    let output = documentation_output(&directory, "built", None)?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let record: Value = serde_json::from_slice(&fs::read(directory.0.join("built/adapter.json"))?)?;
    assert_eq!(
        record.pointer("/settings/missing_links"),
        Some(&json!("placeholder"))
    );
    let rows = record
        .pointer("/pages/0/rewrites")
        .and_then(Value::as_array)
        .ok_or("no rewrites")?;
    assert_eq!(
        rows.iter()
            .map(|r| json!([r["source"], r["line"], r["url"], r["kind"]]))
            .collect::<Vec<_>>(),
        [
            json!(["README.md", 3, "img/side.jpg", "image"]),
            json!(["README.md", 5, "manual.pdf", "attachment"]),
            json!(["README.md", 5, "manual.pdf", "attachment"])
        ]
    );
    Ok(())
}

#[cfg(feature = "documentation")]
#[test]
fn documentation_guide_memo_is_reused_and_equals_a_cold_build() {
    let readme =
        "# Guide\n\nA page with a figure: ![Figure](media/figure.svg)\n\n```json\n{\"a\":1}\n```\n";
    let directory = documentation_fixture(readme);
    let memo = directory.0.join("memo");
    let first = documentation(&directory, "first", Some(&memo)).unwrap();
    assert_eq!(
        (
            &first["format"],
            &first["node"],
            &first["outcome"],
            &first["reason"],
            &first["stored"]
        ),
        (
            &json!("regen.documentation-memo-outcome/1"),
            &json!("guide"),
            &json!("recreated"),
            &json!("no_entry"),
            &json!(true)
        )
    );
    let second = documentation(&directory, "second", Some(&memo)).unwrap();
    assert_eq!(
        (&second["outcome"], &second["reason"], &second["key_sha256"]),
        (
            &json!("reused"),
            &json!("verified_entry"),
            &first["key_sha256"]
        )
    );
    let reused = tree(&directory.0.join("second"));
    assert!(
        reused.contains_key(Path::new("guide/index.html"))
            && reused.contains_key(Path::new("adapter.json"))
    );
    assert_eq!(reused, tree(&directory.0.join("first")));
    // A cold build without a memo, in a fresh directory, gives the same assembly.
    let cold = documentation_fixture(readme);
    assert!(documentation(&cold, "stage", None).is_none());
    assert_eq!(tree(&cold.0.join("stage")), reused);

    // A changed attachment is a declared input: the guide is recreated.
    directory.write(
        "source/media/figure.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"/>"#,
    );
    let third = documentation(&directory, "third", Some(&memo)).unwrap();
    assert_eq!(third["outcome"], "recreated");
    assert!(
        third["changed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == "resources"),
        "{third}"
    );
    let cold = documentation_fixture(readme);
    cold.write(
        "source/media/figure.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"/>"#,
    );
    documentation(&cold, "stage", None);
    assert_eq!(
        tree(&cold.0.join("stage")),
        tree(&directory.0.join("third"))
    );
    let fourth = documentation(&directory, "fourth", Some(&memo)).unwrap();
    assert_eq!(fourth["outcome"], "reused");
    assert_eq!(
        tree(&directory.0.join("fourth")),
        tree(&directory.0.join("third"))
    );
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
/// A source root that is also the renderer root (the ReGen brand): the
/// renderer resources and showcase producer sources copied from this
/// checkout, a home page carrying the document-engine showcase, and the
/// guide pages the landing template links, so the landing is rendered.
fn landing_fixture() -> Directory {
    let directory = Directory::new();
    let source = directory.0.join("source");
    for relative in [
        "examples/site",
        "examples/documentation",
        "libraries/regen-docs",
        "regen.project.json",
        "docs/guide-navigation.json",
        "examples/transformations/inputs/null.json",
        "assets/brand",
        "crates/regen-render/src",
        "crates/regen-render/contracts",
        "crates/regen-cli/starters/shared",
        "crates/regen-cli/src/documentation_showcase.rs",
        "crates/regen-cli/src/format_cli.rs",
        "crates/regen-cli/src/documentation_landing.rs",
    ] {
        copy_from_checkout(&source, relative);
    }
    directory.write(
        "source/README.md",
        b"# ReGen\n\nThe engine:\n\n```regen-showcase\n{\"producer\":\"document-engine\"}\n```\n",
    );
    let mut pages = vec![json!({"source":"README.md","title":"ReGen","slug":"","id":"home"})];
    for slug in [
        "start",
        "diagrams",
        "license",
        "model",
        "trace",
        "verify",
        "formats",
        "adapters",
        "site",
        "edit-from-browser",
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
        pages.push(json!({"source":format!("{slug}.md"),"title":slug,"slug":slug,"id":slug}));
    }
    directory.write("inputs/pages.json", &serde_json::to_vec(&pages).unwrap());
    directory
}
/// `documentation` with the source root as renderer root (three arguments).
fn branded(directory: &Directory, stage: &str, memo: Option<&Path>) -> Output {
    fs::create_dir(directory.0.join(stage)).unwrap();
    let mut command = Command::new(crate::testing::binary());
    command.args(["documentation", "--evidence", "complete"]);
    if let Some(memo) = memo {
        command.arg("--memo-cache").arg(memo);
    }
    command
        .arg(directory.0.join("source"))
        .arg(directory.0.join("inputs"))
        .arg(directory.0.join(stage))
        .invoke()
        .unwrap()
}
fn branded_outcome(directory: &Directory, stage: &str, memo: Option<&Path>) -> Option<Value> {
    let output = branded(directory, stage, memo);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    (!output.stdout.is_empty()).then(|| serde_json::from_slice(&output.stdout).unwrap())
}
/// Rewrite the one stored entry of `memo`, changing the outputs `edit` selects.
/// The entry text up to its outputs (format, key digest and the exact key
/// bytes) and every object stay as stored, so the entry still verifies.
fn tamper(memo: &Path, edit: impl Fn(&mut Value)) {
    let entries: Vec<_> = fs::read_dir(memo.join("entries"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(entries.len(), 1);
    let text = fs::read_to_string(&entries[0]).unwrap();
    let at = text.rfind(",\"outputs\":").unwrap();
    let mut outputs: Value = serde_json::from_str(&text[at + 11..text.len() - 1]).unwrap();
    for output in outputs.as_array_mut().unwrap() {
        edit(output);
    }
    fs::write(
        &entries[0],
        format!("{},\"outputs\":{}}}", &text[..at], outputs),
    )
    .unwrap();
}

#[cfg(feature = "documentation")]
#[test]
fn landing_memo_is_reused_and_a_tampered_entry_is_recreated_inside_the_stage() {
    let directory = landing_fixture();
    let memo = directory.0.join("memo");
    let first = branded_outcome(&directory, "first", Some(&memo)).unwrap();
    assert_eq!(
        (&first["outcome"], &first["reason"], &first["stored"]),
        (&json!("recreated"), &json!("no_entry"), &json!(true))
    );
    let built = tree(&directory.0.join("first"));
    assert!(
        built.contains_key(Path::new("index.html"))
            && built.contains_key(Path::new("native-inputs/landing/site.json")),
        "the landing was rendered"
    );
    // An entry rewritten without a change still verifies: the cases below
    // are refused for their paths, not for their key bytes.
    tamper(&memo, |_| ());
    let second = branded_outcome(&directory, "second", Some(&memo)).unwrap();
    assert_eq!(
        (&second["outcome"], &second["reason"]),
        (&json!("reused"), &json!("verified_entry"))
    );
    assert_eq!(tree(&directory.0.join("second")), built);
    let cold = landing_fixture();
    assert!(branded_outcome(&cold, "stage", None).is_none());
    assert_eq!(
        tree(&cold.0.join("stage")),
        built,
        "the reused landing equals a cold build"
    );

    // Stored paths that leave their place: a landing input outside its prefix
    // (relative escape, absolute), a landing product inside the guide, and an
    // identity that no longer matches its destination.
    let escape = directory.0.join("escape.txt");
    let absolute = directory.0.join("absolute.txt");
    type Edit = Box<dyn Fn(&mut Value)>;
    let cases: [(&str, Edit); 4] = [
        (
            "relative escape",
            Box::new(|output: &mut Value| {
                if output["metadata"]["path"] == "native-inputs/landing/site.json" {
                    output["metadata"]["path"] = json!("../escape.txt");
                    output["id"] = json!("landing-input/../escape.txt");
                }
            }),
        ),
        (
            "absolute path",
            Box::new(move |output: &mut Value| {
                if output["metadata"]["path"] == "native-inputs/landing/site.json" {
                    let path = absolute.to_str().unwrap().to_owned();
                    output["id"] = json!(format!("landing-input/{path}"));
                    output["metadata"]["path"] = json!(path);
                }
            }),
        ),
        (
            "landing product into the guide",
            Box::new(|output: &mut Value| {
                if output["metadata"]["kind"] == "landing"
                    && output["metadata"]["destination"] == "index.html"
                {
                    output["metadata"]["destination"] = json!("guide/index.html");
                    output["id"] = json!("landing/guide/index.html");
                }
            }),
        ),
        (
            "identity differs from destination",
            Box::new(|output: &mut Value| {
                if output["metadata"]["kind"] == "landing"
                    && output["metadata"]["destination"] == "index.html"
                {
                    output["metadata"]["destination"] = json!("other.html");
                    output["id"] = json!("landing/other.html");
                }
            }),
        ),
    ];
    for (index, (case, edit)) in cases.iter().enumerate() {
        tamper(&memo, edit);
        let stage = format!("tampered-{index}");
        let outcome = branded_outcome(&directory, &stage, Some(&memo)).unwrap();
        assert_eq!(
            (&outcome["outcome"], &outcome["reason"], &outcome["stored"]),
            (
                &json!("recreated"),
                &json!("entry_unverified"),
                &json!(true)
            ),
            "{case}"
        );
        assert_eq!(
            tree(&directory.0.join(&stage)),
            built,
            "{case}: the recreated stage equals a cold build"
        );
        assert!(
            !directory.0.join("escape.txt").exists() && !directory.0.join("absolute.txt").exists(),
            "{case}: nothing outside the stage"
        );
    }
    assert!(!escape.exists());
    // The recreated entry replaced the tampered one and is reused.
    assert_eq!(
        branded_outcome(&directory, "again", Some(&memo)).unwrap()["outcome"],
        "reused"
    );
    assert_eq!(tree(&directory.0.join("again")), built);
}

#[cfg(feature = "documentation")]
#[test]
fn documentation_memo_must_be_disjoint_from_the_stage_and_input_roots() {
    let directory = documentation_fixture("# Guide\n");
    let refused = ["stage-0/memo", "inputs/memo", "source", "."];
    for (index, memo) in refused.into_iter().enumerate() {
        let stage = format!("stage-{index}");
        fs::create_dir(directory.0.join(&stage)).unwrap();
        let output = Command::new(crate::testing::binary())
            .arg("documentation")
            .arg("--memo-cache")
            .arg(directory.0.join(memo))
            .arg(directory.0.join("source"))
            .arg(directory.0.join("inputs"))
            .arg(directory.0.join(&stage))
            .invoke()
            .unwrap();
        assert!(!output.status.success(), "{memo}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("--memo-cache"),
            "{memo}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !directory.0.join(memo).join("entries").exists(),
            "{memo}: no memo was created"
        );
        assert_eq!(
            fs::read_dir(directory.0.join(&stage)).unwrap().count(),
            0,
            "{memo}: nothing was written"
        );
    }
    // A memo holding a page source is refused; one elsewhere below the source
    // root (where the assembler keeps it, in the checkout's target/) is not.
    directory.write("source/cache/page.md", b"# Cached\n");
    directory.write("inputs/pages.json", br#"[{"source":"README.md","title":"Guide","slug":"","id":"guide"},{"source":"cache/page.md","title":"Cached","slug":"cached","id":"cached"}]"#);
    fs::create_dir(directory.0.join("holding")).unwrap();
    let output = Command::new(crate::testing::binary())
        .arg("documentation")
        .arg("--memo-cache")
        .arg(directory.0.join("source/cache"))
        .arg(directory.0.join("source"))
        .arg(directory.0.join("inputs"))
        .arg(directory.0.join("holding"))
        .invoke()
        .unwrap();
    assert!(
        !output.status.success() && String::from_utf8_lossy(&output.stderr).contains("page source")
    );
    directory.write(
        "inputs/pages.json",
        br#"[{"source":"README.md","title":"Guide","slug":"","id":"guide"}]"#,
    );
    let inside = documentation(
        &directory,
        "inside",
        Some(&directory.0.join("source/target/memo")),
    )
    .unwrap();
    assert_eq!(inside["outcome"], "recreated");
}
