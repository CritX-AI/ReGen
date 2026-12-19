// SPDX-License-Identifier: Apache-2.0
//! A site's assets and exact files take the host's byte path: they are copied
//! once, never read into memory, recognized by signature and identity on a
//! rebuild, and every build states what it trusted and what it read.
#![cfg(feature = "site")]
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);
impl Directory {
    /// Under cargo's target directory: large files never go to a memory-backed `/tmp`.
    fn new(name: &str) -> Self {
        Self::under(Path::new(env!("CARGO_TARGET_TMPDIR")), name)
    }
    fn under(base: &Path, name: &str) -> Self {
        let path = base.join(format!(
            "regen-site-copies-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    /// A generated file of `length` bytes, written in pieces: never held whole.
    fn generate(&self, name: &str, length: u64, seed: u8) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = fs::File::create(path).unwrap();
        let block: Vec<u8> = (0..1u32 << 20)
            .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
            .collect();
        let mut left = length;
        while left > 0 {
            let n = left.min(block.len() as u64) as usize;
            file.write_all(&block[..n]).unwrap();
            left -= n as u64;
        }
    }
    fn run(&self, extra: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .args(["run", "--root"])
            .arg(&self.0)
            .args(extra)
            .arg("--json")
            .output()
            .unwrap()
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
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
fn count(report: &Value, pointer: &str) -> u64 {
    report["trust"]
        .pointer(pointer)
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("{pointer} in {}", report["trust"]))
}
#[cfg(unix)]
fn inode(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).unwrap().ino()
}
/// Whether the filesystem of `path` is one the host trusts for file identity.
fn trusted(path: &Path) -> bool {
    regen_build::host::trusts_file_identity(&fs::File::open(path).unwrap())
}

const TEMPLATE: &[u8] = br#"<!doctype html><html><head><title>{{ page.title }}</title><link rel="stylesheet" href="{{ assets['style.css'] }}"></head><body><h1>{{ page.title }}</h1><video src="{{ assets['movie.mp4'] }}"></video><a href="{{ asset_base }}/icons.svg#star">star</a></body></html>"#;
const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg"><symbol id="star"></symbol></svg>"#;

/// A one-page site whose assets include a generated video of `video` bytes.
fn site(dir: &Directory, video: u64, extra: &str) {
    dir.write(
        "regen.project.json",
        br#"{"format":"regen.project/1","kind":"site","config":"site.json","input":null,"template":null,"resources":{},"output":"public"}"#,
    );
    dir.write("site.json", json!({"format":"regen.site-config/1","site_id":"copies","site":{"title":"Copies","base_url":"https://example.org","default_language":"en"},
        "languages":[{"code":"en","name":"English","direction":"ltr","data":"language.json"}],
        "pages":[{"translation_id":"home","language":"en","slug":"","template":"page.html","data":"home.json"}],
        "shared":"shared.json","mode":"deployed","adapted_origins":[],
        "assets":[{"resource":"style.css","destination":"assets/style.css"},{"resource":"movie.mp4","destination":"assets/movie.mp4"},{"resource":"icons.svg","destination":"assets/icons.svg"}]})
        .to_string()
        .replacen('{', &format!("{{{extra}"), 1)
        .as_bytes());
    dir.write(
        "language.json",
        br#"{"title":"Copies","description":"Copies"}"#,
    );
    dir.write(
        "shared.json",
        br#"{"title":"Copies","description":"Copies"}"#,
    );
    dir.write("home.json", br#"{"title":"Home","description":"A page"}"#);
    dir.write("page.html", TEMPLATE);
    dir.write("style.css", b"body{color:#000}");
    dir.write("icons.svg", SVG);
    dir.generate("movie.mp4", video, 7);
}

#[test]
fn an_asset_above_every_parse_bound_is_copied_and_reused_without_writing_it_again()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new("video");
    // Above the parsed-input share of the default capacity (an eighth of 256 MiB).
    let video = 40 * 1024 * 1024 + 17;
    site(&dir, video, "");
    let clean = success(&dir.run(&[]));
    assert_eq!(
        count(&clean, "/copies/cloned") + count(&clean, "/copies/streamed"),
        3
    );
    assert_eq!(count(&clean, "/inputs/by_signature"), 0);
    assert_eq!(dir.read("public/assets/movie.mp4"), dir.read("movie.mp4"));
    let inventory = clean["inventory"].as_array().ok_or("missing inventory")?;
    let movie = inventory
        .iter()
        .find(|e| e["path"] == "assets/movie.mp4")
        .ok_or("missing movie in inventory")?;
    assert_eq!(movie["bytes"], json!(video));
    assert_eq!(movie["resource"], "movie.mp4");
    assert!(
        clean["message"]
            .as_str()
            .is_some_and(|message| message.contains("Copies: "))
    );
    #[cfg(unix)]
    let before = inode(&dir.0.join("public/assets/movie.mp4"));
    // One changed content file: no copied byte is written again.
    dir.write(
        "home.json",
        br#"{"title":"Home again","description":"A page"}"#,
    );
    let edit = success(&dir.run(&[]));
    assert_eq!(
        count(&edit, "/copies/cloned") + count(&edit, "/copies/streamed"),
        0
    );
    assert_eq!(
        count(&edit, "/copies/kept") + count(&edit, "/copies/renamed"),
        3
    );
    if trusted(&dir.0.join("movie.mp4")) {
        assert_eq!(count(&edit, "/inputs/by_signature"), 3);
        assert!(count(&edit, "/installed/recognized") >= 3);
    } else {
        assert_eq!(count(&edit, "/inputs/by_signature"), 0);
    }
    #[cfg(unix)]
    assert_eq!(inode(&dir.0.join("public/assets/movie.mp4")), before);
    assert!(String::from_utf8_lossy(&dir.read("public/index.html")).contains("Home again"));
    // An explicit verification reads every input and installed file.
    let verified = success(&dir.run(&["--verify"]));
    assert_eq!(count(&verified, "/inputs/by_signature"), 0);
    assert_eq!(count(&verified, "/installed/recognized"), 0);
    assert_eq!(dir.read("public/assets/movie.mp4"), dir.read("movie.mp4"));
    Ok(())
}

#[test]
fn lost_or_damaged_private_state_means_a_clean_build_never_a_refusal() {
    let dir = Directory::new("lost");
    site(&dir, 4096, "");
    success(&dir.run(&[]));
    let state = dir.0.join(".regen/cache/site/public");
    fs::write(state.join("installed.json"), b"{damaged").unwrap();
    fs::write(state.join("inputs.json"), b"[]").unwrap();
    let damaged = success(&dir.run(&[]));
    assert_eq!(count(&damaged, "/inputs/by_signature"), 0);
    assert_eq!(
        count(&damaged, "/copies/cloned") + count(&damaged, "/copies/streamed"),
        3
    );
    fs::remove_dir_all(dir.0.join(".regen")).unwrap();
    let lost = success(&dir.run(&[]));
    assert_eq!(count(&lost, "/inputs/by_signature"), 0);
    assert_eq!(dir.read("public/assets/style.css"), b"body{color:#000}");
    // A changed asset is read and installed afresh, whatever the index says.
    success(&dir.run(&[]));
    dir.write("style.css", b"body{color:#fff}");
    let changed = success(&dir.run(&[]));
    assert_eq!(
        count(&changed, "/copies/cloned") + count(&changed, "/copies/streamed"),
        1
    );
    assert_eq!(dir.read("public/assets/style.css"), b"body{color:#fff}");
}

#[test]
fn a_filesystem_outside_the_tested_list_reads_every_input() {
    // `/tmp` is memory-backed here: small files only.
    let dir = Directory::under(&std::env::temp_dir(), "untrusted");
    site(&dir, 4096, "");
    success(&dir.run(&[]));
    dir.write("home.json", br#"{"title":"Again","description":"A page"}"#);
    let edit = success(&dir.run(&[]));
    if trusted(&dir.0.join("movie.mp4")) {
        assert_eq!(count(&edit, "/inputs/by_signature"), 3);
    } else {
        assert_eq!(count(&edit, "/inputs/by_signature"), 0);
        assert_eq!(count(&edit, "/installed/recognized"), 0);
    }
    // Reused all the same: read and hashed, never written again.
    assert_eq!(
        count(&edit, "/copies/cloned") + count(&edit, "/copies/streamed"),
        0
    );
}

#[test]
fn exact_files_are_installed_with_exactly_their_bytes_at_their_place() {
    let dir = Directory::new("files");
    site(
        &dir,
        1024,
        r#""files":[{"resource":"robots.txt","destination":"robots.txt"},{"resource":"headers","destination":"_headers"},{"resource":"event/index.html","destination":"de/event/index.html"},{"resource":"event/background.jpg","destination":"de/event/background.jpg"}],"#,
    );
    dir.write("robots.txt", b"User-agent: *\nDisallow:\n");
    dir.write("headers", b"/*\n  X-Frame-Options: DENY\n");
    // Markup that a page template would refuse: exact files are never templated.
    let event = b"<!doctype html><title>{{ not a template }}</title>\n";
    dir.write("event/index.html", event);
    dir.generate("event/background.jpg", 70_000, 3);
    success(&dir.run(&[]));
    assert_eq!(dir.read("public/robots.txt"), b"User-agent: *\nDisallow:\n");
    assert_eq!(
        dir.read("public/_headers"),
        b"/*\n  X-Frame-Options: DENY\n"
    );
    assert_eq!(dir.read("public/de/event/index.html"), event);
    assert_eq!(
        dir.read("public/de/event/background.jpg"),
        dir.read("event/background.jpg")
    );
    // No translated counterpart is invented for an exact file.
    assert!(!dir.0.join("public/en/event").exists());
    assert!(!String::from_utf8_lossy(&dir.read("public/sitemap.xml")).contains("event"));
    // The same collision domain as routes and assets.
    site(
        &dir,
        1024,
        r#""files":[{"resource":"robots.txt","destination":"index.html"}],"#,
    );
    let refused = dir.run(&[]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stdout).contains("collision"));
    assert_eq!(dir.read("public/robots.txt"), b"User-agent: *\nDisallow:\n");
}

#[test]
fn content_addresses_name_the_asset_group_by_its_bytes() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new("addresses");
    site(&dir, 2048, r#""asset_addresses":"content","#);
    let first = success(&dir.run(&[]));
    let path = |report: &Value| {
        report["inventory"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|e| {
                let path = e["path"].as_str()?;
                path.ends_with("/style.css").then(|| path.to_owned())
            })
            .unwrap()
    };
    let named = path(&first);
    assert!(named.starts_with("assets/") && named.len() == "assets//style.css".len() + 64);
    let check_link = |expected: &str, css: &[u8]| -> Result<String, Box<dyn std::error::Error>> {
        let page = String::from_utf8(dir.read("public/index.html"))?;
        let (_, link) = page
            .split_once(r#"<link rel="stylesheet" href=""#)
            .ok_or("missing stylesheet link")?;
        let (href, _) = link.split_once('"').ok_or("unterminated stylesheet URL")?;
        // Decode the template's escaped slashes before resolving the root-relative URL.
        let href = href.replace("&#x2F;", "/");
        assert_eq!(href, format!("/{expected}"));
        assert_eq!(dir.read(&format!("public{href}")), css);
        Ok(page)
    };
    check_link(&named, b"body{color:#000}")?;
    // A prose edit keeps the group's name; a changed asset renames the group.
    dir.write("home.json", br#"{"title":"Prose","description":"A page"}"#);
    assert_eq!(path(&success(&dir.run(&[]))), named);
    dir.write("style.css", b"body{color:#123}");
    let renamed = path(&success(&dir.run(&[])));
    assert_ne!(renamed, named);
    assert!(!dir.0.join("public").join(&named).exists());
    let rebuilt = check_link(&renamed, b"body{color:#123}")?;
    let old_digest = named.split('/').nth(1).ok_or("missing asset digest")?;
    assert_eq!(old_digest.len(), 64);
    assert!(!rebuilt.contains(old_digest), "{rebuilt}");
    Ok(())
}

#[test]
fn a_summary_record_binds_each_copy_by_its_staged_bytes() {
    let dir = Directory::new("summary");
    site(&dir, 3000, "");
    let report = success(&dir.run(&["--evidence", "summary"]));
    // A record implies verification: nothing is taken by signature.
    assert_eq!(count(&report, "/inputs/by_signature"), 0);
    let summary: Value =
        serde_json::from_slice(&dir.read(".regen/runs/public/regen-summary.json")).unwrap();
    // Inputs and products both carry the three copies with their lengths.
    for side in ["inputs", "outputs"] {
        let bytes = summary[side]["bytes"].as_u64().unwrap();
        assert!(bytes >= 3000 + SVG.len() as u64, "{side}: {summary}");
    }
    assert_eq!(summary["outputs"]["count"], json!(5));
}

#[test]
fn content_addresses_and_rebuilds_use_the_checked_asset_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new("derived");
    site(
        &dir,
        1024,
        r#""asset_addresses":"content","minify":{"css":true,"js":true},"files":[{"resource":"style.css","destination":"exact.css"}],"#,
    );
    let mut config: Value = serde_json::from_slice(&dir.read("site.json"))?;
    let assets = config
        .get_mut("assets")
        .and_then(Value::as_array_mut)
        .ok_or("missing assets")?;
    assets.push(json!({"resource":"script.mjs","destination":"assets/script.mjs"}));
    assets.push(json!({"resource":"mapped.js","destination":"assets/mapped.js"}));
    dir.write("site.json", &serde_json::to_vec(&config)?);
    let css = b"/* Notes */\nbody { color: #000; }\n";
    let compacted_css = b"body{color:#000}";
    let script = b"/* Note */\nconst x = 1;";
    let mapped = b"const x = 1;\n//# sourceMappingURL=script.js.map\n";
    dir.write("style.css", css);
    dir.write("script.mjs", script);
    dir.write("mapped.js", mapped);

    let first = success(&dir.run(&[]));
    let path = |report: &Value, suffix: &str| {
        report
            .get("inventory")?
            .as_array()?
            .iter()
            .filter_map(|row| row.get("path").and_then(Value::as_str))
            .find(|path| path.ends_with(suffix))
            .map(str::to_owned)
    };
    let stylesheet = path(&first, "/style.css").ok_or("missing stylesheet")?;
    let javascript = path(&first, "/script.mjs").ok_or("missing script")?;
    let mapped_path = path(&first, "/mapped.js").ok_or("missing mapped script")?;
    assert_eq!(dir.read(&format!("public/{stylesheet}")), compacted_css);
    let linked = format!("&#x2F;{}", stylesheet.replace('/', "&#x2F;"));
    assert!(String::from_utf8_lossy(&dir.read("public/index.html")).contains(&linked));
    assert_eq!(dir.read(&format!("public/{javascript}")), b"const x=1;");
    assert_eq!(dir.read(&format!("public/{mapped_path}")), mapped);
    assert_eq!(dir.read("public/exact.css"), css);
    assert_eq!(
        first
            .pointer("/processing/processors/js/unchanged/0/reason")
            .and_then(Value::as_str),
        Some("source_map")
    );

    dir.write(
        "home.json",
        br#"{"title":"Updated","description":"A page"}"#,
    );
    let second = success(&dir.run(&[]));
    for language in ["css", "js"] {
        // The matching inventory also lets every platform reuse the mapped
        // script's unchanged result without running the processor again.
        for (field, expected) in [
            ("processed", 0),
            ("derived_created", 0),
            ("derived_reused", 1),
        ] {
            assert_eq!(
                second
                    .pointer(&format!("/processing/processors/{language}/{field}"))
                    .and_then(Value::as_u64),
                Some(expected)
            );
        }
    }
    assert_eq!(count(&second, "/copies/cloned"), 0);
    assert_eq!(count(&second, "/copies/streamed"), 0);
    let page = dir.read("public/index.html");
    dir.write(
        "style.css",
        b"/* Different notes */\nbody { color: #000; }\n",
    );
    let third = success(&dir.run(&[]));
    assert_eq!(
        path(&third, "/style.css").as_deref(),
        Some(stylesheet.as_str())
    );
    assert_eq!(dir.read("public/index.html"), page);
    assert_ne!(dir.read("public/exact.css"), css);
    assert_eq!(
        third
            .pointer("/processing/processors/css/derived_created")
            .and_then(Value::as_u64),
        Some(1)
    );

    // Making the previous receipt match a changed installed file does not
    // authorize serving that file as this input's compacted stylesheet.
    let fake = b"body{color:#111}";
    dir.write(&format!("public/{stylesheet}"), fake);
    let receipt_path = ".regen/cache/site/public/installed.json";
    let mut receipts: Value = serde_json::from_slice(&dir.read(receipt_path))?;
    let receipt = receipts
        .get_mut("copies")
        .and_then(Value::as_array_mut)
        .and_then(|copies| {
            copies.iter_mut().find(|r| {
                r.pointer("/copy/binding/destination")
                    .and_then(Value::as_str)
                    == Some(stylesheet.as_str())
            })
        })
        .ok_or("missing stylesheet receipt")?;
    *receipt
        .pointer_mut("/copy/binding/sha256")
        .ok_or("missing copy digest")? = json!(regen_core::sha256(fake));
    dir.write(receipt_path, &serde_json::to_vec(&receipts)?);
    success(&dir.run(&[]));
    assert_eq!(dir.read(&format!("public/{stylesheet}")), compacted_css);
    Ok(())
}

#[test]
fn the_site_guard_scans_stylesheet_assets_even_without_css_compaction() {
    let dir = Directory::new("stylesheet-guard");
    site(
        &dir,
        1024,
        r#""minify":{"html":true},"files":[{"resource":"exact.css","destination":"exact.css"}],"#,
    );
    dir.write("exact.css", b"p { white-space: pre-line }");
    dir.write(
        "page.html",
        String::from_utf8_lossy(TEMPLATE)
            .replace("</body>", "<p>A   B</p></body>")
            .as_bytes(),
    );
    let protected = b"pre { white-space: pre-wrap }\npre code { white-space: pre }";
    dir.write("style.css", protected);
    let first = success(&dir.run(&[]));
    assert!(String::from_utf8_lossy(&dir.read("public/index.html")).contains("<p>A B</p>"));
    assert_eq!(dir.read("public/assets/style.css"), protected);
    assert_eq!(first.pointer("/processing/guards/0"), None);

    let guard = b"p { white-space: pre-line }";
    dir.write("style.css", guard);
    let second = success(&dir.run(&[]));
    assert!(String::from_utf8_lossy(&dir.read("public/index.html")).contains("<p>A   B</p>"));
    assert_eq!(dir.read("public/assets/style.css"), guard);
    assert_eq!(
        second
            .pointer("/processing/guards/0/path")
            .and_then(Value::as_str),
        Some("assets/style.css")
    );
    assert_eq!(
        second
            .pointer("/processing/guards/0/offset")
            .and_then(Value::as_u64),
        Some(4)
    );
}

#[cfg(feature = "evidence-zip")]
#[test]
fn complete_reuse_keeps_edits_but_recomputes_a_damaged_receipt()
-> Result<(), Box<dyn std::error::Error>> {
    use regen_core::evidence::read::Archive;

    let dir = Directory::new("derived-evidence");
    site(&dir, 1024, r#""minify":{"css":true},"#);
    dir.write("style.css", b"p { color: red }");
    let companion = || -> Result<Value, Box<dyn std::error::Error>> {
        let file = fs::File::open(dir.0.join(".regen/runs/public/regen-evidence.zip"))?;
        let mut archive = Archive::open(file)?;
        let mut bytes = Vec::new();
        archive.read("site-processing.json", &mut bytes)?;
        Ok(serde_json::from_slice(&bytes)?)
    };
    success(&dir.run(&["--evidence", "complete"]));
    let first = companion()?;
    assert_eq!(
        first.pointer("/products/0/delivered/sha256"),
        Some(&json!(regen_core::sha256(
            &dir.read("public/assets/style.css")
        )))
    );
    assert!(first.pointer("/products/0/edits/0").is_some());

    dir.write(
        "home.json",
        br#"{"title":"Rebuilt","description":"A page"}"#,
    );
    let reused = success(&dir.run(&["--evidence", "complete"]));
    assert_eq!(
        reused
            .pointer("/processing/processors/css/derived_reused")
            .and_then(Value::as_u64),
        Some(1)
    );
    assert_eq!(companion()?, first);

    let receipt_path = ".regen/cache/site/public/installed.json";
    let mut receipts: Value = serde_json::from_slice(&dir.read(receipt_path))?;
    let first_edit_end = receipts
        .get_mut("copies")
        .and_then(Value::as_array_mut)
        .and_then(|copies| {
            copies
                .iter_mut()
                .find_map(|r| r.pointer_mut("/compaction/edits/0/end"))
        })
        .ok_or("missing cached edit")?;
    *first_edit_end = json!(0);
    dir.write(receipt_path, &serde_json::to_vec(&receipts)?);
    let rebuilt = success(&dir.run(&["--evidence", "complete"]));
    assert_eq!(
        rebuilt
            .pointer("/processing/processors/css/derived_created")
            .and_then(Value::as_u64),
        Some(1)
    );
    assert_eq!(companion()?, first);
    Ok(())
}

const PROCESSING_TEMPLATE: &str = "<!doctype html><title>Offsets</title><!-- café removed --><h1   id=\"top\"  >{{ page.title }}</h1><p   class=\"summary\" >{{ page.description }}</p>";
const PROCESSING_CSS: &[u8] = b"/* Notes */\np { color: red; }\n";

fn processing_site(dir: &Directory) {
    site(dir, 1024, "");
    dir.write("page.html", PROCESSING_TEMPLATE.as_bytes());
    dir.write("style.css", PROCESSING_CSS);
    dir.write(
        "home.json",
        r#"{"title":"Café   notes","description":"Read   this"}"#.as_bytes(),
    );
}

fn set_minify(dir: &Directory, minify: Value) -> Result<(), Box<dyn std::error::Error>> {
    let mut config: Value = serde_json::from_slice(&dir.read("site.json"))?;
    config
        .as_object_mut()
        .ok_or("missing site configuration")?
        .insert("minify".into(), minify);
    dir.write("site.json", &serde_json::to_vec(&config)?);
    Ok(())
}

#[test]
fn omitted_and_empty_minify_deliver_the_same_uncompacted_site()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new("minify-default");
    processing_site(&dir);
    let run = || success(&dir.run(&["--evidence", "none"]));
    let absent = run();
    let page = dir.read("public/index.html");
    assert!(std::str::from_utf8(&page)?.contains(r#"<h1   id="top"  >Café   notes</h1>"#));
    assert_eq!(dir.read("public/assets/style.css"), PROCESSING_CSS);

    set_minify(&dir, json!({}))?;
    let empty = run();
    assert_eq!(dir.read("public/index.html"), page);
    assert_eq!(dir.read("public/assets/style.css"), PROCESSING_CSS);
    assert_eq!(absent.get("inventory"), empty.get("inventory"));
    for build in [absent, empty] {
        assert_eq!(build.pointer("/processing/processors"), Some(&json!({})));
    }

    for invalid in [json!({"typo": true}), json!({"css": "true"})] {
        set_minify(&dir, invalid)?;
        let output = dir.run(&["--evidence", "none"]);
        assert!(!output.status.success());
        assert_eq!(dir.read("public/index.html"), page);
        assert_eq!(dir.read("public/assets/style.css"), PROCESSING_CSS);
    }
    Ok(())
}

#[test]
fn processing_summary_binds_the_installed_products() -> Result<(), Box<dyn std::error::Error>> {
    use regen_core::{evidence::Summary, sha256};

    let dir = Directory::new("processing-summary");
    processing_site(&dir);
    set_minify(&dir, json!({"html": true, "css": true}))?;
    let report = success(&dir.run(&["--evidence", "summary"]));
    for processor in ["css", "html"] {
        let stats = report
            .pointer(&format!("/processing/processors/{processor}"))
            .ok_or("missing processor counts")?;
        assert_eq!(stats.get("processed"), Some(&json!(1)));
        assert_eq!(stats.get("faults"), Some(&json!(0)));
        assert_eq!(stats.get("discarded"), Some(&json!([])));
        let bytes = |key| {
            stats
                .get(key)
                .and_then(Value::as_u64)
                .ok_or("missing byte count")
        };
        assert!(
            bytes("bytes_after")? < bytes("bytes_before")?,
            "{processor}: {stats}"
        );
    }
    let message = report
        .get("message")
        .and_then(Value::as_str)
        .ok_or("missing summary line")?;
    assert!(message.contains("Processors: css, html."), "{message}");

    let path = ".regen/runs/public/regen-summary.json";
    let summary_bytes = dir.read(path);
    assert_eq!(Summary::operation(&summary_bytes)?, "regen.site");
    let summary: Value = serde_json::from_slice(&summary_bytes)?;
    let mut bindings = Vec::new();
    let mut total_bytes = 0;
    for (role, destination) in [
        ("copy", "assets/icons.svg"),
        ("copy", "assets/movie.mp4"),
        ("copy", "assets/style.css"),
        ("product", "index.html"),
        ("product", "sitemap.xml"),
    ] {
        let bytes = dir.read(&format!("public/{destination}"));
        bindings.push((role, destination, bytes.len(), sha256(&bytes)));
        total_bytes += bytes.len();
    }
    assert_eq!(
        summary.get("outputs"),
        Some(&json!({
            "bytes": total_bytes,
            "count": bindings.len(),
            "set_sha256": sha256(&serde_json::to_vec(&bindings)?),
        }))
    );
    assert_eq!(dir.read("public/assets/style.css"), b"p{color:red}");
    let page = dir.read("public/index.html");
    assert!(std::str::from_utf8(&page)?.contains(r#"<h1 id="top">Café notes</h1>"#));

    success(&dir.run(&["--evidence", "none"]));
    assert!(!dir.0.join(path).exists());
    assert!(!dir.0.join(".regen/runs/public/regen-evidence.zip").exists());
    assert_eq!(dir.read("public/index.html"), page);
    Ok(())
}

#[cfg(feature = "evidence-zip")]
#[test]
fn complete_processing_record_replays_edits_and_points_into_delivered_html()
-> Result<(), Box<dyn std::error::Error>> {
    use regen_core::{contracts::Limits, evidence::read::Archive, sha256};
    use std::ops::Range;

    fn range(row: &Value, start: &str, end: &str) -> Option<Range<usize>> {
        let offset = |key: &str| usize::try_from(row.get(key)?.as_u64()?).ok();
        Some(offset(start)?..offset(end)?)
    }

    let dir = Directory::new("processing-complete");
    processing_site(&dir);
    success(&dir.run(&["--evidence", "summary"]));
    let original_page = dir.read("public/index.html");
    let summary: Value =
        serde_json::from_slice(&dir.read(".regen/runs/public/regen-summary.json"))?;

    set_minify(&dir, json!({"html": true, "css": true}))?;
    success(&dir.run(&["--evidence", "complete"]));
    let file = fs::File::open(dir.0.join(".regen/runs/public/regen-evidence.zip"))?;
    let mut archive = Archive::open(file)?;
    let mut member = |path: &str| -> regen_core::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        archive.read(path, &mut bytes)?;
        Ok(bytes)
    };
    let record: Value = serde_json::from_slice(&member("site-processing.json")?)?;
    assert_eq!(
        record.get("format"),
        Some(&json!("regen.site-processing/1"))
    );
    assert_eq!(
        record.get("package_sha256"),
        Some(
            summary
                .pointer("/producer/sha256")
                .ok_or("missing producer digest")?
        )
    );
    let products = record
        .get("products")
        .and_then(Value::as_array)
        .ok_or("missing processed products")?;
    let page = dir.read("public/index.html");
    let css = dir.read("public/assets/style.css");
    for (path, processor, input, delivered) in [
        (
            "index.html",
            "html",
            original_page.as_slice(),
            page.as_slice(),
        ),
        ("assets/style.css", "css", PROCESSING_CSS, css.as_slice()),
    ] {
        let mut rows = products
            .iter()
            .filter(|row| row.get("path").and_then(Value::as_str) == Some(path));
        let product = rows.next().ok_or("missing processed product")?;
        assert!(rows.next().is_none(), "{path} recorded twice");
        assert_eq!(
            product.get("processor").and_then(Value::as_str),
            Some(processor)
        );
        for (binding, bytes) in [("input", input), ("delivered", delivered)] {
            assert_eq!(
                product.get(binding),
                Some(&json!({"bytes": bytes.len(), "sha256": sha256(bytes)}))
            );
        }
        let edits = product
            .get("edits")
            .and_then(Value::as_array)
            .ok_or("missing edits")?;
        assert!(!edits.is_empty(), "{path} was not compacted");
        let mut replayed = Vec::with_capacity(delivered.len());
        let mut previous = 0;
        for edit in edits {
            let range = range(edit, "start", "end").ok_or("missing edit range")?;
            let replacement = edit
                .get("replacement")
                .and_then(Value::as_str)
                .ok_or("missing replacement")?;
            assert!(range.end <= input.len() && replacement.len() < range.len());
            replayed.extend_from_slice(input.get(previous..range.start).ok_or("unordered edits")?);
            replayed.extend_from_slice(replacement.as_bytes());
            previous = range.end;
        }
        replayed.extend_from_slice(input.get(previous..).ok_or("invalid last edit")?);
        assert_eq!(replayed, delivered, "{path}");
    }
    assert_eq!(products.len(), 2);

    let index: Value = serde_json::from_slice(&member("regen-site.json")?)?;
    let shard = index
        .pointer("/page_reports/0/report/destination")
        .and_then(Value::as_str)
        .ok_or("missing page report path")?;
    let decoded = regen_render::site::page_report::decode(&member(shard)?, &Limits::bounded())?;
    let elements = decoded
        .pointer("/page/elements")
        .and_then(Value::as_array)
        .ok_or("missing elements")?;
    let expected = [
        r#"<h1 id="top">"#,
        "Café notes",
        r#"<p class="summary">"#,
        "Read this",
    ];
    let mut slices = Vec::new();
    for element in elements {
        let offsets =
            range(element, "output_start", "output_end").ok_or("missing element range")?;
        let slice = std::str::from_utf8(page.get(offsets).ok_or("invalid element range")?)?;
        assert!(slice == "<title>" || expected.contains(&slice), "{slice:?}");
        slices.push(slice);
    }
    for slice in expected {
        assert!(slices.contains(&slice), "{slice}: {slices:?}");
    }

    let observations = decoded
        .pointer("/page/rendering/observations")
        .and_then(Value::as_array)
        .ok_or("missing rendering observations")?;
    let mut boundary = 0;
    let mut emits = Vec::new();
    for emit in observations
        .iter()
        .filter(|row| row.get("event").and_then(Value::as_str) == Some("emit"))
    {
        let offsets = range(emit, "start", "end").ok_or("missing emit range")?;
        assert_eq!(offsets.start, boundary);
        boundary = offsets.end;
        emits.push(std::str::from_utf8(
            page.get(offsets).ok_or("invalid emit range")?,
        )?);
    }
    assert_eq!(boundary, page.len());
    assert!(
        emits.contains(&"Café notes") && emits.contains(&"Read this"),
        "{emits:?}"
    );
    Ok(())
}
