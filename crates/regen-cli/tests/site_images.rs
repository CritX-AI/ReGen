// SPDX-License-Identifier: Apache-2.0
//! Exercise image delivery through an isolated copy of the CLI. The native
//! fixture speaks the executable protocol without linking any image codecs.
#[path = "fixtures/site_images_helper.rs"]
mod helper;

use regen_build::executable::TARGET;
use regen_core::{contracts::Limits, sha256};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

type Fallible<T = ()> = Result<T, Box<dyn std::error::Error>>;
const REGEN: &str = if cfg!(windows) { "regen.exe" } else { "regen" };
const HELPER: &str = if cfg!(windows) {
    "regen-site-images.exe"
} else {
    "regen-site-images"
};
const DESCRIPTOR: &str = "regen-site-images.descriptor.json";
const CSS: &[u8] = b"/* Keep for editing. */\np { color: red; }\n";
const TEMPLATE: &str = r#"<!doctype html><html lang="en"><head><title>{{ page.title }}</title><link rel="stylesheet" href="{{ assets['style.css'] }}"></head><body><!-- Editing note --><h1>{{ page.title }}</h1>{% if images is defined %}{% for item in images.gallery %}<p>{{ item.original }} {{ item.width }}×{{ item.height }}</p><img alt="Fixture" src="{{ item.variants[0].url }}" data-type="{{ item.variants[0].type }}" width="{{ item.variants[0].width }}" height="{{ item.variants[0].height }}" srcset="{% for variant in item.variants %}{{ variant.url }} {{ variant.width }}w{% if not loop.last %}, {% endif %}{% endfor %}">{% endfor %}{% else %}<p>No image context</p>{% endif %}</body></html>"#;
static NEXT: AtomicU64 = AtomicU64::new(0);

fn main() -> Fallible {
    let mut args = std::env::args_os().skip(1).peekable();
    let argument_count = args.len();
    // The test executable doubles as the fixture when installed under the
    // helper name. The host passes only its fixed, absolute descriptor path.
    if let Some(first) = args.peek().map(Path::new)
        && first.is_absolute()
        && first.file_name() == Some(DESCRIPTOR.as_ref())
    {
        assert_eq!(argument_count, 1);
        assert!(std::env::var_os("REGEN_SITE_PARENT").is_none());
        #[cfg(target_os = "macos")]
        check_seatbelt(first)?;
        return helper::run(first);
    }
    if TARGET == "unavailable" {
        return Ok(());
    }
    let mut list = false;
    let mut exact = false;
    let mut only_ignored = false;
    let mut filters = Vec::new();
    let mut skips = Vec::new();
    while let Some(arg) = args.next() {
        match arg.to_str().ok_or("test option is not UTF-8")? {
            "--list" => list = true,
            "--exact" => exact = true,
            "--ignored" => only_ignored = true,
            "--skip" => skips.push(args.next().ok_or("--skip needs a filter")?),
            "--color" | "--format" | "--test-threads" => {
                args.next().ok_or("test option needs a value")?;
            }
            option if option.starts_with('-') => {}
            _ => filters.push(arg),
        }
    }
    macro_rules! cases {
        ($($test:ident),* $(,)?) => {
            [$( (stringify!($test), $test as fn() -> Fallible) ),*]
        };
    }
    let cases = cases![
        unused_image_stage_preserves_the_site_and_does_not_require_a_working_helper,
        planned_destinations_cannot_overlap_or_share_a_stem,
        registration_refuses_missing_invalid_and_wrong_hash_packages_before_installation,
        native_helper_derives_checked_variants_for_run_and_preview,
        common_v1_helper_batches_a_v2_site_beyond_one_invocation,
    ];
    let mut failed = 0;
    for (name, test) in cases {
        let matches = |filter: &std::ffi::OsString| {
            let filter = filter.to_string_lossy();
            if exact {
                name == filter
            } else {
                name.contains(filter.as_ref())
            }
        };
        if only_ignored
            || (!filters.is_empty() && !filters.iter().any(matches))
            || skips.iter().any(matches)
        {
            continue;
        }
        if list {
            println!("{name}: test");
            continue;
        }
        match std::panic::catch_unwind(test) {
            Ok(Ok(())) => println!("test {name} ... ok"),
            Ok(Err(error)) => {
                eprintln!("test {name} ... FAILED: {error}");
                failed += 1;
            }
            Err(_) => {
                eprintln!("test {name} ... FAILED");
                failed += 1;
            }
        }
    }
    if failed != 0 {
        return Err(format!("{failed} site image tests failed").into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn check_seatbelt(descriptor: &Path) -> Fallible {
    assert_eq!(std::env::current_dir()?, Path::new("/"));
    let _root = fs::File::open("/")?;
    // Both installation layouts contain this file next to the descriptor.
    // Granting read access to the whole directory would expose its bytes.
    let Err(error) = fs::File::open(descriptor.with_file_name("unregistered")) else {
        return Err("Seatbelt allowed an unregistered sibling read".into());
    };
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    Ok(())
}

struct Site(PathBuf);
impl Site {
    fn new() -> Fallible<Self> {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "regen-cli-site-images-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let site = Self(path);
        fs::create_dir_all(site.0.join("bin"))?;
        link_or_copy(
            Path::new(env!("CARGO_BIN_EXE_regen")),
            &site.0.join("bin").join(REGEN),
        )?;
        site.write("regen.project.json", br#"{"format":"regen.project/1","kind":"site","config":"site.json","input":null,"template":null,"resources":{},"output":"public"}"#)?;
        for path in ["language.json", "shared.json", "home.json"] {
            site.write(path, br#"{"title":"Gallery","description":"Fixture site"}"#)?;
        }
        site.write("page.html", TEMPLATE.as_bytes())?;
        site.write("style.css", CSS)?;
        site.write("photos/z.png", b"zebra")?;
        site.write("photos/a.png", b"antelope")?;
        Ok(site)
    }

    fn write(&self, name: &str, body: &[u8]) -> io::Result<()> {
        let path = self.0.join("project").join(name);
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("missing fixture parent"))?;
        fs::create_dir_all(parent)?;
        fs::write(path, body)
    }

    fn config(&self, config: &Value) -> Fallible {
        self.write("site.json", &serde_json::to_vec(config)?)?;
        Ok(())
    }

    fn command(&self, subcommand: &str) -> Command {
        let mut command = Command::new(self.0.join("bin").join(REGEN));
        command
            .current_dir(&self.0)
            .env_remove("REGEN_EVIDENCE")
            .env("REGEN_SITE_PARENT", "host-only")
            .args([subcommand, "--root", "project"])
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> io::Result<Output> {
        self.command("run").arg("--json").args(args).output()
    }

    fn public(&self) -> PathBuf {
        self.0.join("project/public")
    }

    fn install(&self, executable: &Path, layout: &str) -> Fallible<String> {
        let dir = self.0.join(layout);
        fs::create_dir_all(&dir)?;
        link_or_copy(executable, &dir.join(HELPER))?;
        let descriptor = descriptor(&sha256(&fs::read(executable)?))?;
        fs::write(dir.join(DESCRIPTOR), &descriptor)?;
        #[cfg(target_os = "macos")]
        fs::write(dir.join("unregistered"), b"host-only")?;
        Ok(sha256(&descriptor))
    }
}
impl Drop for Site {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn link_or_copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::copy(from, to).map(drop)
}

fn config(mode: &str, images: Option<Value>) -> Fallible<Value> {
    let mut value = json!({"format":"regen.site-config/1","site_id":"gallery",
        "site":{"title":"Gallery","base_url":"https://example.org/demo/","default_language":"en"},
        "languages":[{"code":"en","name":"English","direction":"ltr","data":"language.json"}],
        "pages":[{"translation_id":"home","language":"en","slug":"","template":"page.html","data":"home.json"},
            {"translation_id":"detail","language":"en","slug":"photos/detail","template":"page.html","data":"home.json"}],
        "assets":[{"resource":"style.css","destination":"assets/style.css"}],"shared":"shared.json",
        "mode":mode,"mount":"manual","adapted_origins":[]});
    if let Some(images) = images {
        set(&mut value, "images", images)?;
    }
    Ok(value)
}

fn set(value: &mut Value, field: &str, data: Value) -> Fallible {
    value
        .as_object_mut()
        .ok_or("expected an object")?
        .insert(field.into(), data);
    Ok(())
}

fn recipe() -> Value {
    json!({"name":"gallery","originals":["photos/z.png","photos/a.png"],
        "destination":"assets/gallery/","widths":[8,2,4,8],"output":{"media_type":"image/png"}})
}

fn image_site() -> Fallible<Value> {
    config("deployed", Some(json!([recipe()])))
}

fn descriptor(package_sha256: &str) -> Fallible<Vec<u8>> {
    let binding = |id, bytes: &[u8]| json!({"id":id,"version":"1.0.0","sha256":sha256(bytes)});
    let media = |media_type, profile| json!({"media_type":media_type,"profile":profile});
    let jpeg = media(
        "image/jpeg",
        binding(
            "regen-site-images:jpeg",
            include_bytes!("../../../providers/site-images/contracts/jpeg.profile.txt"),
        ),
    );
    let png = media(
        "image/png",
        binding(
            "regen-site-images:png",
            include_bytes!("../../../providers/site-images/contracts/png.profile.txt"),
        ),
    );
    let recipe = binding(
        "urn:regen:site-images:recipe:1",
        include_bytes!("../../../providers/site-images/contracts/recipe.schema.json"),
    );
    let record = binding(
        "urn:regen:site-images:record:1",
        include_bytes!("../../../providers/site-images/contracts/record.schema.json"),
    );
    Ok(serde_json::to_vec(
        &json!({"format":"regen.adapter/1","id":"regen-site-images",
        "version":env!("CARGO_PKG_VERSION"),"package_sha256":package_sha256,"contract_major":1,
        "minor_min":0,"minor_max":0,"operations":[{"operation":"transform","inputs":[jpeg,png],
        "outputs":[jpeg,png,media("application/json",record)],"config_schema":recipe,"result_schema":recipe,
        "determinism":"pure_deterministic","inverse_relations":[],"limits":Limits::bounded(),
        "required_capabilities":[],"streaming":true}],"license_expression":"Apache-2.0",
        "notices":[],"dependencies":[],"targets":[TARGET]}),
    )?)
}

fn output_text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn success(output: &Output) -> Fallible<Value> {
    assert!(output.status.success(), "{}", output_text(output));
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn refused(output: &Output, expected: &[&str]) {
    let text = output_text(output);
    assert!(!output.status.success(), "{text}");
    for needle in expected {
        assert!(text.contains(needle), "missing {needle:?}: {text}");
    }
}

fn snapshot(root: &Path) -> io::Result<BTreeMap<PathBuf, Vec<u8>>> {
    fn visit(path: &Path, root: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) -> io::Result<()> {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                visit(&path, root, files)?;
            } else {
                let relative = path.strip_prefix(root).map_err(io::Error::other)?;
                files.insert(relative.to_owned(), fs::read(&path)?);
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    visit(root, root, &mut files)?;
    Ok(files)
}

fn unused_image_stage_preserves_the_site_and_does_not_require_a_working_helper() -> Fallible {
    let site = Site::new()?;
    site.config(&config("deployed", None)?)?;
    let clean = success(&site.run(&[])?)?;
    assert!(clean.pointer("/processing/processors/images").is_none());
    let baseline = snapshot(&site.public())?;
    assert!(
        fs::read_to_string(site.public().join("manual/index.html"))?.contains("No image context")
    );
    fs::write(site.0.join("bin").join(DESCRIPTOR), b"not a descriptor")?;
    for images in [None, Some(json!([]))] {
        site.config(&config("deployed", images)?)?;
        let rebuilt = success(&site.run(&[])?)?;
        assert!(rebuilt.pointer("/processing/processors/images").is_none());
        assert_eq!(snapshot(&site.public())?, baseline);
    }
    Ok(())
}

fn planned_destinations_cannot_overlap_or_share_a_stem() -> Fallible {
    let site = Site::new()?;
    site.config(&config("deployed", None)?)?;
    success(&site.run(&[])?)?;
    let baseline = snapshot(&site.public())?;
    let mut duplicate_stem = recipe();
    set(
        &mut duplicate_stem,
        "originals",
        json!(["photos/z.png", "other/z.jpg"]),
    )?;
    let mut competing = recipe();
    set(&mut competing, "name", json!("other_gallery"))?;
    let mut asset = image_site()?;
    // The fixture only emits a capped 3px z variant; the 8px upper-bound
    // destination is still unavailable to another asset.
    set(
        &mut asset,
        "assets",
        json!([{"resource":"style.css","destination":"assets/gallery/z-8w.png"}]),
    )?;
    for invalid in [
        asset,
        config("deployed", Some(json!([duplicate_stem])))?,
        config("deployed", Some(json!([recipe(), competing])))?,
    ] {
        site.config(&invalid)?;
        let output = site.run(&[])?;
        let text = output_text(&output);
        assert!(!output.status.success(), "{text}");
        assert!(
            !text.contains("site_images_helper"),
            "planning must run before registration: {text}"
        );
        assert!(
            text.contains("collision") || text.contains("stem"),
            "{text}"
        );
        assert_eq!(snapshot(&site.public())?, baseline);
    }
    Ok(())
}

fn registration_refuses_missing_invalid_and_wrong_hash_packages_before_installation() -> Fallible {
    let site = Site::new()?;
    site.config(&config("deployed", None)?)?;
    success(&site.run(&[])?)?;
    let baseline = snapshot(&site.public())?;
    site.config(&image_site()?)?;
    let decoy = site.0.join("project").join(HELPER);
    fs::write(&decoy, b"not a registered helper")?;
    mark_executable(&decoy)?;
    fs::write(
        site.0.join("project").join(DESCRIPTOR),
        descriptor(&sha256(&fs::read(&decoy)?))?,
    )?;
    let missing = site
        .command("run")
        .arg("--json")
        .env("PATH", site.0.join("project"))
        .env("REGEN_SITE_IMAGES", &decoy)
        .output()?;
    let check = |output: &Output| -> Fallible {
        refused(
            output,
            &[
                "site_images_helper",
                "regen-site-images",
                "beside regen",
                "remove",
            ],
        );
        assert_eq!(snapshot(&site.public())?, baseline);
        Ok(())
    };
    check(&missing)?;
    let dir = site.0.join("bin");
    fs::write(dir.join(DESCRIPTOR), b"{}")?;
    check(&site.run(&[])?)?;
    fs::write(dir.join(DESCRIPTOR), descriptor(&"0".repeat(64))?)?;
    check(&site.run(&[])?)?;
    let executable = dir.join(HELPER);
    fs::write(&executable, b"a different executable")?;
    mark_executable(&executable)?;
    let wrong = site.run(&[])?;
    refused(&wrong, &["SHA-256"]);
    check(&wrong)?;
    Ok(())
}

fn mark_executable(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn native_helper_derives_checked_variants_for_run_and_preview() -> Fallible {
    let site = Site::new()?;
    let fixture = std::env::current_exe()?;
    let identity = site.install(&fixture, "bin")?;
    record_refusals(&site)?;
    #[cfg(target_os = "linux")]
    reuse_originals(&fixture)?;
    content_addresses(&fixture)?;
    #[cfg(feature = "watch-http")]
    preview(&fixture)?;
    #[cfg(feature = "evidence-zip")]
    complete_evidence(&site, &identity)?;
    #[cfg(not(feature = "evidence-zip"))]
    drop(identity);
    Ok(())
}

fn common_v1_helper_batches_a_v2_site_beyond_one_invocation() -> Fallible {
    let site = Site::new()?;
    site.install(&std::env::current_exe()?, "bin")?;
    // Three variants use seven streams per original plus four fixed streams.
    // 293 originals therefore cannot fit a single common:1 invocation.
    let mut originals = Vec::new();
    for index in 0..293 {
        let name = format!("photos/bulk-{index:03}.png");
        site.write(&name, format!("original {index}").as_bytes())?;
        originals.push(name);
    }
    let mut recipe = recipe();
    set(&mut recipe, "originals", json!(originals))?;
    site.config(&config("deployed", Some(json!([recipe])))?)?;
    let report = success(&site.run(&["--capacity", "bounded", "--evidence", "none"])?)?;
    assert_eq!(
        report
            .pointer("/convenience/capacity")
            .and_then(Value::as_str),
        Some("regen.site-capacity.bounded/2"),
    );
    counts(&report, 293, 879, 879, 0)?;
    let assets = site.public().join("manual/assets/gallery");
    assert_eq!(fs::read(assets.join("bulk-000-2w.png"))?, b"original 0:2");
    assert_eq!(fs::read(assets.join("bulk-292-8w.png"))?, b"original 292:6");
    Ok(())
}

fn processor(report: &Value) -> Fallible<&Value> {
    Ok(report
        .pointer("/processing/processors/images")
        .ok_or("missing image processor summary")?)
}

fn counts(report: &Value, processed: u64, variants: u64, created: u64, reused: u64) -> Fallible {
    let images = processor(report)?;
    for (field, count) in [
        ("processed", processed),
        ("variants", variants),
        ("derived_created", created),
        ("derived_reused", reused),
    ] {
        assert_eq!(
            images.get(field).and_then(Value::as_u64),
            Some(count),
            "{field}: {images}"
        );
    }
    Ok(())
}

fn record_refusals(site: &Site) -> Fallible {
    site.config(&image_site()?)?;
    let clean = success(&site.run(&[])?)?;
    counts(&clean, 2, 5, 5, 0)?;
    let baseline = snapshot(&site.public())?;
    for fault in [
        "wrong-sha",
        "wrong-length",
        "missing-variant",
        "extra-variant",
        "duplicate-key",
        "wrong-recipe",
        "wrong-provider",
    ] {
        site.write("photos/z.png", format!("tamper:{fault}").as_bytes())?;
        let output = site.run(&[])?;
        refused(&output, &["site_images_record"]);
        assert_eq!(snapshot(&site.public())?, baseline, "{fault}");
    }
    site.write("photos/z.png", b"refuse")?;
    site.write("photos/a.png", b"refuse")?;
    refused(
        &site.run(&[])?,
        &[
            "site_images_refusal",
            "photos/z.png",
            "photos/a.png",
            "fixture_pixels",
            "11",
            "10",
            "use a smaller fixture original",
            "https://regen.critx.ai/guide/workload-size/",
        ],
    );
    assert_eq!(snapshot(&site.public())?, baseline);
    site.write("photos/z.png", b"zebra")?;
    site.write("photos/a.png", b"antelope")?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn reuse_originals(fixture: &Path) -> Fallible {
    let site = Site::new()?;
    site.install(fixture, "bin")?;
    let mut originals = vec!["photos/z.png".to_owned(), "photos/a.png".to_owned()];
    for index in 0..18 {
        let original = format!("photos/p{index:02}.png");
        site.write(&original, format!("fixture original {index}").as_bytes())?;
        originals.push(original);
    }
    let mut recipe = recipe();
    set(&mut recipe, "originals", json!(originals))?;
    site.config(&config("deployed", Some(json!([recipe])))?)?;
    let clean = success(&site.run(&[])?)?;
    counts(&clean, 20, 59, 59, 0)?;
    let assets = site.public().join("manual/assets/gallery");
    let first = snapshot(&assets)?;
    assert_eq!(first.len(), 59);
    assert_eq!(
        processor(&clean)?
            .get("bytes_after")
            .and_then(Value::as_u64),
        Some(first.values().map(|bytes| bytes.len() as u64).sum())
    );
    site.write(
        "home.json",
        br#"{"title":"New prose","description":"Same images"}"#,
    )?;
    let edited = success(&site.run(&[])?)?;
    counts(&edited, 0, 59, 0, 59)?;
    assert_eq!(snapshot(&assets)?, first);
    let page = fs::read_to_string(site.public().join("manual/index.html"))?;
    assert!(page.contains("New prose"));
    damaged_receipts(&site, &assets, &first)?;
    // This marker makes the fixture reject an invocation with other originals.
    site.write("photos/z.png", b"only-alone:changed")?;
    let replaced = success(&site.run(&[])?)?;
    counts(&replaced, 1, 59, 2, 57)?;
    let mut expected = first;
    expected.insert("z-2w.png".into(), b"only-alone:changed:2".to_vec());
    expected.insert("z-4w.png".into(), b"only-alone:changed:3".to_vec());
    assert_eq!(snapshot(&assets)?, expected);
    let cached = success(&site.run(&[])?)?;
    counts(&cached, 0, 59, 0, 59)?;
    assert_eq!(snapshot(&assets)?, expected);
    Ok(())
}

#[cfg(target_os = "linux")]
fn damaged_receipts(site: &Site, assets: &Path, expected: &BTreeMap<PathBuf, Vec<u8>>) -> Fallible {
    let second_slot = assets.join("z-4w.png");
    fs::remove_file(&second_slot)?;
    let missing = success(&site.run(&[])?)?;
    counts(&missing, 1, 59, 2, 57)?;
    assert_eq!(&snapshot(assets)?, expected);
    // Same length, wrong bytes. Neither a stale digest nor a partially staged
    // first slot may keep this original's variant set alive.
    fs::write(second_slot, b"wrong:3")?;
    let changed = success(&site.run(&[])?)?;
    counts(&changed, 1, 59, 2, 57)?;
    assert_eq!(&snapshot(assets)?, expected);

    let path = site
        .0
        .join("project/.regen/cache/site/public/installed.json");
    let mut receipts: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let original = receipts
        .pointer_mut("/images/gallery/0")
        .ok_or("missing original receipt")?;
    set(original, "height", json!(42))?;
    fs::write(path, serde_json::to_vec(&receipts)?)?;
    let forged = success(&site.run(&[])?)?;
    counts(&forged, 20, 59, 59, 0)?;
    assert_eq!(&snapshot(assets)?, expected);
    assert!(detail_page(&site.public())?.contains("photos/z.png 3×3"));
    Ok(())
}

fn variants() -> [(&'static str, &'static [u8]); 5] {
    [
        ("z-2w.png", b"zebra:2"),
        ("z-4w.png", b"zebra:3"),
        ("a-2w.png", b"antelope:2"),
        ("a-4w.png", b"antelope:4"),
        ("a-8w.png", b"antelope:6"),
    ]
}

fn detail_page(tree: &Path) -> Fallible<String> {
    Ok(fs::read_to_string(tree.join("manual/photos/detail/index.html"))?.replace("&#x2F;", "/"))
}

fn content_addresses(fixture: &Path) -> Fallible {
    let site = Site::new()?;
    // Prove the supported package layout without an adjacent helper.
    site.install(fixture, "lib/regen")?;
    site.write(
        "regen.project.json",
        br#"{"format":"regen.project/1","kind":"site","config":"site.json","input":null,"template":null,"resources":{"photos/z.png":"mapped/original.png"},"output":"public"}"#,
    )?;
    fs::remove_file(site.0.join("project/photos/z.png"))?;
    site.write("mapped/original.png", b"zebra")?;
    let source = [
        ("assets/style.css".to_owned(), CSS),
        ("assets/original-z.png".to_owned(), b"zebra".as_slice()),
    ]
    .into_iter()
    .chain(variants().map(|(name, bytes)| (format!("assets/gallery/{name}"), bytes)))
    .map(|(name, bytes)| (name, bytes.len() as u64, sha256(bytes)))
    .collect::<Vec<_>>();
    let entries = source
        .iter()
        .map(|(name, bytes, sha)| (name.as_str(), *bytes, sha.as_str()))
        .collect::<Vec<_>>();
    let digest = regen_render::site::asset_group_digest(&entries);
    for (mode, prefix) in [("deployed", "/demo/manual/"), ("offline", "../../")] {
        let mut selected = config(mode, Some(json!([recipe()])))?;
        set(&mut selected, "asset_addresses", json!("content"))?;
        set(
            &mut selected,
            "assets",
            json!([{"resource":"style.css","destination":"assets/style.css"},
            {"resource":"photos/z.png","destination":"assets/original-z.png"}]),
        )?;
        site.config(&selected)?;
        let run = success(&site.run(&[])?)?;
        let tree = site.public();
        let assets = tree.join(format!("manual/assets/{digest}"));
        for (name, bytes) in variants() {
            assert_eq!(fs::read(assets.join("gallery").join(name))?, bytes);
        }
        assert_eq!(fs::read(assets.join("original-z.png"))?, b"zebra");
        assert_eq!(fs::read(assets.join("style.css"))?, CSS);
        assert_eq!(snapshot(&assets)?.len(), 7);
        let page = detail_page(&tree)?;
        let z = page
            .find("photos/z.png 3×3")
            .ok_or("missing oriented z dimensions")?;
        let a = page
            .find("photos/a.png 6×6")
            .ok_or("missing oriented a dimensions")?;
        assert!(z < a, "declared order was lost: {page}");
        let base = format!("{prefix}assets/{digest}/");
        assert!(
            page.contains(&format!("href=\"{base}style.css\"")),
            "{page}"
        );
        assert!(
            page.contains(&format!(
                "srcset=\"{base}gallery/z-2w.png 2w, {base}gallery/z-4w.png 3w\""
            )),
            "{page}"
        );
        assert!(page.contains(&format!("srcset=\"{base}gallery/a-2w.png 2w, {base}gallery/a-4w.png 4w, {base}gallery/a-8w.png 6w\"")), "{page}");
        assert!(
            page.contains("data-type=\"image/png\" width=\"2\" height=\"2\""),
            "{page}"
        );
        assert_eq!(
            processor(&run)?.get("bytes_before").and_then(Value::as_u64),
            Some(13)
        );
    }
    Ok(())
}

#[cfg(feature = "watch-http")]
fn preview(fixture: &Path) -> Fallible {
    let site = Site::new()?;
    site.install(fixture, "bin")?;
    let mut selected = image_site()?;
    set(&mut selected, "minify", json!({"html":true,"css":true}))?;
    site.config(&selected)?;
    let output = site.command("preview").args(["--ticks", "1"]).output()?;
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    assert_eq!(
        text.matches("Preview does not compact HTML, CSS or JavaScript.")
            .count(),
        1,
        "{text}"
    );
    let tree = site.public().join("current");
    let page = detail_page(&tree)?;
    assert!(page.contains("<!-- Editing note -->"), "{page}");
    assert!(page.contains("srcset=\"/demo/manual/assets/gallery/z-2w.png 2w, /demo/manual/assets/gallery/z-4w.png 3w\""), "{page}");
    assert_eq!(fs::read(tree.join("manual/assets/style.css"))?, CSS);
    assert_eq!(
        fs::read(tree.join("manual/assets/gallery/z-4w.png"))?,
        b"zebra:3"
    );
    Ok(())
}

#[cfg(feature = "evidence-zip")]
fn complete_evidence(site: &Site, identity: &str) -> Fallible {
    use regen_core::{StreamHasher, evidence::read::Archive};

    let report = success(&site.run(&["--evidence", "complete"])?)?;
    counts(&report, 2, 5, 5, 0)?;
    let file = fs::File::open(site.0.join("project/.regen/runs/public/regen-evidence.zip"))?;
    let mut archive = Archive::open(file)?;
    let mut bytes = Vec::new();
    archive.read("site-processing.json", &mut bytes)?;
    let companion: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        companion.get("format").and_then(Value::as_str),
        Some("regen.site-processing/1")
    );
    let rows = companion
        .get("derived_images")
        .and_then(Value::as_array)
        .ok_or("missing derived images")?;
    assert_eq!(rows.len(), 2);
    let spec = json!({"format":"regen.site-images.variants/1","widths":[2,4,8],"output":{"type":"image/png"}});
    let spec_bytes = serde_json::to_vec(&spec)?;
    for (row, (original, width, body)) in rows.iter().zip([
        ("photos/z.png", 3, b"zebra".as_slice()),
        ("photos/a.png", 6, b"antelope".as_slice()),
    ]) {
        let input = sha256(body);
        let mut hash = StreamHasher::default();
        for field in [
            b"regen.site-images.key/1".as_slice(),
            input.as_bytes(),
            &spec_bytes,
            identity.as_bytes(),
        ] {
            hash.update(&(field.len() as u64).to_be_bytes());
            hash.update(field);
        }
        let key = hash.finish();
        assert_eq!(row.get("inputs"), Some(&json!([input])));
        assert_eq!(row.get("normalized_recipe"), Some(&spec));
        assert_eq!(
            row.get("helper_identity").and_then(Value::as_str),
            Some(identity)
        );
        assert_eq!(row.get("key").and_then(Value::as_str), Some(key.as_str()));
        assert_eq!(row.pointer("/record/key"), row.get("key"));
        assert_eq!(
            row.pointer("/record/name").and_then(Value::as_str),
            Some(original)
        );
        assert_eq!(
            row.pointer("/record/width").and_then(Value::as_u64),
            Some(width)
        );
        let claimed = row
            .pointer("/record/variants")
            .and_then(Value::as_array)
            .ok_or("missing variant record")?;
        let stem = Path::new(original)
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("missing original stem")?;
        for variant in claimed {
            let slot = variant
                .get("artifact")
                .and_then(Value::as_str)
                .and_then(|id| id.rsplit('/').next())
                .ok_or("missing declared output slot")?;
            let installed = fs::read(
                site.public()
                    .join(format!("manual/assets/gallery/{stem}-{slot}w.png")),
            )?;
            assert_eq!(
                variant.get("bytes").and_then(Value::as_u64),
                Some(installed.len() as u64)
            );
            assert_eq!(variant.get("sha256"), Some(&json!(sha256(&installed))));
        }
    }
    Ok(())
}
