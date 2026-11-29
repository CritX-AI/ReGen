// SPDX-License-Identifier: Apache-2.0
//! Multilingual site consumer for the public API and optional CLI.
//! No execution, grammar, runtime or browser qualification is claimed by source.
#[path = "../tests/site_support/mod.rs"]
mod fixture;
use regen_build::{
    self as build, ExecutionIdentity, PackageIdentity, ProviderRegistry,
    host::{HostRoot, InstallOutcome},
};
use regen_core::{Error, NeverCancel, Result, contracts::Limits, sha256};
use regen_formats::json::Document;
use regen_render::site::{self, provider::SiteProvider};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};
fn io(error: std::io::Error) -> Error {
    Error::invalid("site_consumer_io", error.to_string())
}
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io)?;
    file.write_all(bytes).map_err(io)
}
fn package(path: &Path, limits: &Limits) -> Result<PackageIdentity> {
    let mut file = fs::File::open(path).map_err(io)?;
    let length = file.metadata().map_err(io)?.len();
    PackageIdentity::from_reader(&mut file, length, limits.stream_bytes, &NeverCancel)
}
fn implementation(identity: &ExecutionIdentity<'_>) -> Value {
    json!({"adapter_id":identity.adapter_id,"version":identity.version,
    "package_sha256":identity.package.sha256(),"descriptor_sha256":sha256(identity.descriptor),"runtime_closure":{"sha256":sha256(identity.runtime_closure),"bytes":identity.runtime_closure.len()}})
}
fn runtime(package: &PackageIdentity) -> Result<Vec<u8>> {
    fixture::bytes(
        &json!({"format":"regen.site-consumer-runtime/1","package_sha256":package.sha256(),
    "sources":[{"name":"site","sha256":sha256(include_bytes!("../src/site.rs"))},{"name":"routes","sha256":sha256(include_bytes!("../src/site/routes.rs"))},
        {"name":"site-provider","sha256":sha256(include_bytes!("../src/site/provider.rs"))},{"name":"template","sha256":sha256(include_bytes!("../src/template.rs"))},
        {"name":"site-composition","sha256":sha256(include_bytes!("../src/site/composition.rs"))},{"name":"site-links","sha256":sha256(include_bytes!("../src/site/links.rs"))},
        {"name":"site-navigation","sha256":sha256(include_bytes!("../src/site/navigation.rs"))},
        {"name":"page-report","sha256":sha256(include_bytes!("../src/site/page_report.rs"))},
        {"name":"site-results-schema","sha256":sha256(site::RESULT_SCHEMA)},
        {"name":"html","sha256":sha256(include_bytes!("../src/html.rs"))},{"name":"fixture","sha256":sha256(include_bytes!("../tests/site_support/mod.rs"))}],
    "isolation":"trusted_in_process","runtime_custody":"not_independently_qualified","qualification":"not_claimed"}),
    )
}
fn sources(root: &Path, prepared: &fixture::Prepared) -> Result<Vec<String>> {
    let mut args = Vec::new();
    let mut inventory = Vec::new();
    for (index, blob) in prepared.fixture.blobs.iter().enumerate() {
        let path = format!("input-{index}.bin");
        write(&root.join(&path), &blob.bytes)?;
        args.push("--source".into());
        args.push(format!("{}={path}", blob.artifact.id()));
        inventory.push(json!({"logical_name":blob.name,"artifact":blob.artifact,"path":path}));
    }
    write(
        &root.join("source-inventory.json"),
        &fixture::bytes(&inventory)?,
    )?;
    write(&root.join("plan.json"), &prepared.plan)?;
    Ok(args)
}
fn require(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::invalid("site_consumer_invariant", message))
    }
}
fn receipt(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes)
        .map_err(|error| Error::invalid("site_consumer_receipt", error.to_string()))
}
fn verify_payload(report: &Value, path: &str, bytes: &[u8]) -> Result<()> {
    let rows = report["payloads"]
        .as_array()
        .ok_or_else(|| Error::missing("site payload receipts"))?;
    let mut matches = rows.iter().filter(|row| row["destination"] == path);
    let row = matches
        .next()
        .ok_or_else(|| Error::missing("exact page payload receipt"))?;
    require(matches.next().is_none(), "ambiguous payload receipt")?;
    require(
        row["artifact"]["bytes"].as_u64() == Some(bytes.len() as u64)
            && row["artifact"]["sha256"].as_str() == Some(sha256(bytes).as_str()),
        "installed payload differs from exact report",
    )
}
fn verified_page(
    root: &HostRoot,
    bytes: &[u8],
    report: &Value,
    path: &str,
    limits: &Limits,
) -> Result<regen_render::html::DomNode> {
    verify_payload(report, path, bytes)?;
    require(
        report.get("pages").is_none(),
        "obsolete whole-site report wire",
    )?;
    let pages = report["page_reports"]
        .as_array()
        .ok_or_else(|| Error::missing("native page report index"))?;
    let mut pages = pages.iter().filter(|page| page["destination"] == path);
    let entry = pages
        .next()
        .ok_or_else(|| Error::missing("exact native page report locator"))?;
    require(pages.next().is_none(), "ambiguous native page receipt")?;
    let destination = entry["report"]["destination"]
        .as_str()
        .ok_or_else(|| Error::missing("exact report destination"))?;
    let id = entry["id"]
        .as_str()
        .ok_or_else(|| Error::missing("page identity"))?;
    require(
        destination == format!("regen-site-pages/{id}.json"),
        "page report path differs from manifest",
    )?;
    let artifact: regen_core::ArtifactStorage =
        serde_json::from_value(entry["report"]["artifact"].clone())
            .map_err(|error| Error::invalid("page_report", error.to_string()))?;
    require(
        artifact.profile() == &site::profile()?
            && artifact.id() == site::artifact_id(destination)
            && artifact.role() == artifact.id(),
        "mixed report artifact/profile",
    )?;
    let body_bytes = root.capture(destination, limits.report_bytes.min(limits.stream_bytes))?;
    artifact.verify(&body_bytes)?;
    verify_payload(report, destination, &body_bytes)?;
    let body = site::page_report::decode(&body_bytes, limits)?;
    require(
        body["site_id"] == report["site_id"] && body["configuration"] == report["configuration"],
        "mixed site page report",
    )?;
    require(
        ["id", "translation_id", "language", "destination"]
            .iter()
            .all(|key| body["page"][*key] == entry[*key]),
        "mixed page report identity",
    )?;
    require(
        body["page"]["navigation"].is_array() && body["page"]["elements"].is_array(),
        "incomplete native page report",
    )?;
    let document = regen_render::html::parse(
        bytes,
        "consumer-page",
        &regen_render::html::ParsePolicy::document_recovery(),
        limits,
        &NeverCancel,
    )?;
    let Some(regen_render::html::DomNode {
        value: regen_render::html::NodeValue::Comment { text },
        ..
    }) = document.tree().children.last()
    else {
        return Err(Error::invalid(
            "site_consumer_marker",
            "native trailing generation marker missing",
        ));
    };
    let mut parts = text.split(' ');
    require(
        parts.next() == Some("regen-source-binding/1"),
        "unknown page marker",
    )?;
    let hash = parts
        .next()
        .ok_or_else(|| Error::missing("source-generation binding"))?;
    require(
        hash.len() == 64
            && hash
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "invalid source-generation binding",
    )?;
    let locator = parts
        .next()
        .and_then(|part| part.strip_suffix("regen-site.json"))
        .ok_or_else(|| Error::missing("public report locator"))?;
    let parents = path.bytes().filter(|byte| *byte == b'/').count();
    require(
        parts.next().is_none()
            && locator.len() == parents * 3
            && locator
                .as_bytes()
                .as_chunks::<3>()
                .0
                .iter()
                .all(|part| part == b"../"),
        "marker does not name the exact route-owned report",
    )?;
    let start = bytes
        .len()
        .checked_sub(text.len() + 7)
        .ok_or_else(|| Error::missing("final marker bytes"))?;
    require(
        bytes[start..].starts_with(b"<!--")
            && bytes.ends_with(b"-->")
            && &bytes[start + 4..bytes.len() - 3] == text.as_bytes(),
        "native marker does not own exact final suffix bytes",
    )?;
    // Compare display semantics only after independently binding each complete
    // page (including its marker) to its own accepted report.
    let mut detached = document.into_tree();
    detached.children.pop();
    Ok(detached)
}
fn same_dom(left: &regen_render::html::DomNode, right: &regen_render::html::DomNode) -> bool {
    left.value == right.value
        && left.children.len() == right.children.len()
        && left
            .children
            .iter()
            .zip(&right.children)
            .all(|(left, right)| same_dom(left, right))
        && match (left.template.as_deref(), right.template.as_deref()) {
            (None, None) => true,
            (Some(left), Some(right)) => same_dom(left, right),
            _ => false,
        }
}
fn verified_packet(root: &Path, report: &Value, limits: &Limits) -> Result<Value> {
    let bytes = fs::read(root.join("offline-packet.json")).map_err(io)?;
    verify_payload(report, "offline-packet.json", &bytes)?;
    let packet = receipt(&bytes)?;
    let rows = packet["payloads"]
        .as_array()
        .ok_or_else(|| Error::missing("offline packet receipts"))?;
    let host = HostRoot::authorize(root)?;
    for row in rows {
        let path = row["destination"]
            .as_str()
            .ok_or_else(|| Error::missing("packet destination"))?;
        let bytes = host.capture(path, limits.stream_bytes)?;
        verify_payload(report, path, &bytes)?;
        require(
            row["artifact"]["bytes"].as_u64() == Some(bytes.len() as u64)
                && row["artifact"]["sha256"].as_str() == Some(sha256(&bytes).as_str()),
            "offline packet differs from exact installed payload",
        )?;
    }
    Ok(packet)
}
fn same_packet(left: &Value, right: &Value) -> bool {
    let (Some(left), Some(right)) = (left.as_object(), right.as_object()) else {
        return false;
    };
    if left.len() != right.len()
        || left
            .iter()
            .any(|(key, value)| key != "payloads" && right.get(key) != Some(value))
    {
        return false;
    }
    let (Some(left), Some(right)) = (left["payloads"].as_array(), right["payloads"].as_array())
    else {
        return false;
    };
    left.len() == right.len()
        && left.iter().zip(right).all(|(left, right)| {
            if left["destination"] != right["destination"] {
                return false;
            }
            let (Some(left), Some(right)) =
                (left["artifact"].as_object(), right["artifact"].as_object())
            else {
                return false;
            };
            left.len() == right.len()
                && left
                    .iter()
                    .all(|(key, value)| key == "sha256" || right.get(key) == Some(value))
        })
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err(Error::invalid(
            "usage",
            "site_consumer NEW_DIRECTORY EXPLICIT_SITE_ENABLED_REGEN_EXECUTABLE",
        ));
    }
    let root = PathBuf::from(&args[0]);
    let cli = fs::canonicalize(&args[1]).map_err(io)?;
    fs::create_dir(&root).map_err(io)?;
    let root = fs::canonicalize(root).map_err(io)?;
    let api_root = root.join("api");
    let cli_root = root.join("cli");
    fs::create_dir(&api_root).map_err(io)?;
    fs::create_dir(&cli_root).map_err(io)?;
    let limits = Limits::bounded();
    let api_package = package(&std::env::current_exe().map_err(io)?, &limits)?;
    let api_runtime = runtime(&api_package)?;
    site::provider::with_descriptor(
        api_package.sha256(),
        &["image/svg+xml"],
        |descriptor| -> Result<()> {
            let descriptor_bytes = build::descriptor_json(descriptor, limits.control_bytes)?;
            let identity = ExecutionIdentity {
                adapter_id: "regen-site",
                version: env!("CARGO_PKG_VERSION"),
                package: &api_package,
                descriptor: &descriptor_bytes,
                runtime_closure: &api_runtime,
            };
            let prepared =
                fixture::prepare(fixture::Fixture::new(true)?, &implementation(&identity))?;
            sources(&api_root, &prepared)?;
            write(&api_root.join("descriptor.json"), &descriptor_bytes)?;
            write(&api_root.join("runtime.json"), &api_runtime)?;
            let document = Document::parse(&prepared.plan, &limits)?;
            let reader = prepared.reader()?;
            let provider = SiteProvider::new(descriptor)?;
            let mut registry = ProviderRegistry::default();
            registry.register(None, &provider, &identity, &limits)?;
            registry.bind_policy_bytes("site", &prepared.policy, &limits)?;
            let evaluation = build::wire::with_plan(&document, |plan| {
                build::evaluate(plan, "multilingual-api", &reader, &registry, &NeverCancel)
            })?;
            let host = HostRoot::authorize(&api_root)?;
            let installed = host.install(
                &evaluation.generation,
                &prepared.destinations,
                "site",
                &limits,
            )?;
            require(
                installed.outcome == InstallOutcome::New && installed.synchronized,
                "API installation did not establish new generation",
            )?;
            write(
                &api_root.join("evaluation.json"),
                &evaluation.report_json()?,
            )?;
            write(
                &api_root.join("final-inventory.json"),
                &evaluation.generation.inventory_json()?,
            )?;
            Ok(())
        },
    )??;
    // Copy the explicitly selected actual CLI package and observe those bytes.
    fs::copy(&cli, cli_root.join("package.bin")).map_err(io)?;
    let cli_package = package(&cli_root.join("package.bin"), &limits)?;
    let cli_runtime = runtime(&cli_package)?;
    let command = site::provider::with_descriptor(
        cli_package.sha256(),
        &["image/svg+xml"],
        |descriptor| -> Result<Vec<String>> {
            let descriptor_bytes = build::descriptor_json(descriptor, limits.control_bytes)?;
            let identity = ExecutionIdentity {
                adapter_id: "regen-site",
                version: env!("CARGO_PKG_VERSION"),
                package: &cli_package,
                descriptor: &descriptor_bytes,
                runtime_closure: &cli_runtime,
            };
            let prepared =
                fixture::prepare(fixture::Fixture::new(true)?, &implementation(&identity))?;
            let source_args = sources(&cli_root, &prepared)?;
            let baseline = build::json::with_descriptor(&cli_package, |d| {
                build::descriptor_json(d, limits.control_bytes)
            })?;
            write(&cli_root.join("baseline-descriptor.json"), &baseline)?;
            write(&cli_root.join("site-descriptor.json"), &descriptor_bytes)?;
            write(&cli_root.join("runtime.json"), &cli_runtime)?;
            let mut command = vec![
                "site-build".into(),
                "--root".into(),
                cli_root
                    .to_str()
                    .ok_or_else(|| Error::invalid("path", "UTF-8 explicit root required"))?
                    .into(),
                "--package".into(),
                "package.bin".into(),
                "--descriptor".into(),
                "baseline-descriptor.json".into(),
                "--runtime-closure".into(),
                "runtime.json".into(),
                "--plan".into(),
                "plan.json".into(),
                "--request".into(),
                "multilingual-cli".into(),
                "--output".into(),
                "site".into(),
                "--json".into(),
            ];
            command.extend(source_args);
            Ok(command)
        },
    )??;
    write(&cli_root.join("command.json"), &fixture::bytes(&command)?)?;
    let result = Command::new(&cli).args(&command).output().map_err(io)?;
    write(&cli_root.join("stdout.json"), &result.stdout)?;
    write(&cli_root.join("stderr.txt"), &result.stderr)?;
    require(
        result.status.success(),
        "actual optional CLI site-build failed; retained stdout/stderr",
    )?;
    let api_site = api_root.join("site");
    let cli_site = cli_root.join("site");
    let api_report = receipt(&fs::read(api_site.join("regen-site.json")).map_err(io)?)?;
    let cli_report = receipt(&fs::read(cli_site.join("regen-site.json")).map_err(io)?)?;
    let same_sources = api_report["configuration"] == cli_report["configuration"]
        && api_report["resources"] == cli_report["resources"];
    let api_host = HostRoot::authorize(&api_site)?;
    let cli_host = HostRoot::authorize(&cli_site)?;
    for path in [
        "index.html",
        "ueber-uns/index.html",
        "en/index.html",
        "en/about/index.html",
    ] {
        let api_bytes = fs::read(api_site.join(path)).map_err(io)?;
        let cli_bytes = fs::read(cli_site.join(path)).map_err(io)?;
        let api_page = verified_page(&api_host, &api_bytes, &api_report, path, &limits)?;
        let cli_page = verified_page(&cli_host, &cli_bytes, &cli_report, path, &limits)?;
        require(
            same_dom(&api_page, &cli_page),
            "API/CLI native page semantics differ",
        )?;
        if same_sources {
            require(
                api_bytes == cli_bytes,
                "equal source closures produced different page bytes",
            )?;
        }
    }
    for path in ["assets/logo.svg", "sitemap.xml"] {
        let api_bytes = fs::read(api_site.join(path)).map_err(io)?;
        let cli_bytes = fs::read(cli_site.join(path)).map_err(io)?;
        verify_payload(&api_report, path, &api_bytes)?;
        verify_payload(&cli_report, path, &cli_bytes)?;
        require(api_bytes == cli_bytes, "API/CLI opaque payload mismatch")?;
    }
    let api_packet = verified_packet(&api_site, &api_report, &limits)?;
    let cli_packet = verified_packet(&cli_site, &cli_report, &limits)?;
    require(
        same_packet(&api_packet, &cli_packet),
        "API/CLI offline packet semantics differ",
    )?;
    if same_sources {
        require(
            api_packet == cli_packet,
            "equal source closures produced different packet receipts",
        )?;
    }
    // A current recovery journal must be explicitly cleaned before another install.
    let cleanup = Command::new(&cli)
        .args([
            "recover",
            "--root",
            cli_root
                .to_str()
                .ok_or_else(|| Error::invalid("path", "UTF-8 root"))?,
            "--output",
            "site",
            "--action",
            "cleanup",
            "--json",
        ])
        .output()
        .map_err(io)?;
    write(&cli_root.join("cleanup.json"), &cleanup.stdout)?;
    require(cleanup.status.success(), "CLI cleanup did not complete")?;
    // Tamper an actual captured template. The existing source binding must reject
    // before install and retain the accepted current page byte-for-byte.
    let before = fs::read(cli_root.join("site/index.html")).map_err(io)?;
    let inventory: Value =
        serde_json::from_slice(&fs::read(cli_root.join("source-inventory.json")).map_err(io)?)
            .map_err(|e| Error::invalid("fixture", e.to_string()))?;
    let template = inventory
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["logical_name"] == "page.html"))
        .and_then(|r| r["path"].as_str())
        .ok_or_else(|| Error::missing("page template receipt"))?;
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(cli_root.join(template))
        .map_err(io)?;
    file.write_all(b"{% if broken %}").map_err(io)?;
    drop(file);
    let rejected = Command::new(&cli).args(&command).output().map_err(io)?;
    write(&cli_root.join("rejection.json"), &rejected.stdout)?;
    write(&cli_root.join("rejection.stderr.txt"), &rejected.stderr)?;
    require(
        !rejected.status.success(),
        "changed declared source was not rejected",
    )?;
    require(
        before == fs::read(cli_root.join("site/index.html")).map_err(io)?,
        "failed attempt replaced last-good site",
    )?;
    write(
        &root.join("consumer-result.json"),
        &fixture::bytes(
            &json!({"api":"completed","cli":"completed","payloads":"independently_bound_equal_semantics","same_source_closure":same_sources,"changed_source":"rejected_last_good_preserved",
        "qualification":"not_claimed","browser_verification":"not_run","domain_acceptance":"not_recorded","external_action":"not_authorized"}),
        )?,
    )
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{}: {}", error.code, error.message);
        std::process::exit(1);
    }
}
