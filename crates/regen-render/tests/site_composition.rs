// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "site")]
mod site_support;
use regen_core::{ArtifactStorage, NeverCancel, contracts::Limits};
use regen_render::{
    site::{self, ResourceKind},
    template,
};
use serde_json::json;
use site_support::{Fixture, binding};

fn replace(fixture: &mut Fixture, name: &str, bytes: Vec<u8>) {
    let blob = fixture.blobs.iter_mut().find(|b| b.name == name).unwrap();
    blob.artifact = ArtifactStorage::capture(
        blob.artifact.id(),
        blob.artifact.role(),
        blob.artifact.media_type(),
        blob.artifact.profile().clone(),
        &bytes,
    )
    .unwrap();
    blob.bytes = bytes;
}
fn entry(fixture: &mut Fixture, source: &str) {
    replace(fixture, "page.html", source.as_bytes().to_vec());
}
fn root(fixture: &mut Fixture, kind: ResourceKind, value: serde_json::Value) {
    fixture
        .add(
            "root.json",
            "root-context",
            kind,
            if kind == ResourceKind::GeneratedData {
                "site-generated-data"
            } else {
                "source"
            },
            (
                "application/json",
                binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES).unwrap(),
            ),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
    fixture.config.root_context = Some("root.json".into());
}
fn trust(fixture: &mut Fixture) {
    fixture.config.trusted_safe_inputs = fixture
        .blobs
        .iter()
        .filter(|b| {
            matches!(
                b.kind,
                ResourceKind::Template | ResourceKind::Data | ResourceKind::GeneratedData
            )
        })
        .map(|b| b.artifact.id().into())
        .chain(std::iter::once("site-config".into()))
        .collect();
}
fn inventory(fixture: &mut Fixture, entries: serde_json::Value) {
    fixture
        .add(
            "static.json",
            "static-inventory",
            ResourceKind::StaticInventory,
            "site-static-inventory",
            (
                "application/json",
                binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES).unwrap(),
            ),
            serde_json::to_vec(
                &json!({"format":"regen.site-static-inventory/1","entries":entries}),
            )
            .unwrap(),
        )
        .unwrap();
    fixture.config.static_inventory = Some("static.json".into());
}
fn declared(id: &str, media: &str, bytes: u64) -> serde_json::Value {
    let artifact = ArtifactStorage::capture(
        id,
        "separate-static",
        media,
        binding(
            "asset-inventory-and-opaque-copy",
            regen_core::PROFILES_BYTES,
        )
        .unwrap(),
        b"synthetic binding declaration",
    )
    .unwrap();
    let mut value = serde_json::to_value(artifact).unwrap();
    value["bytes"] = json!(bytes);
    value
}
fn page(site: &site::Inspection) -> &site::PageRecord {
    site.report
        .pages
        .iter()
        .find(|p| p.language == "de" && p.translation_id == "home")
        .unwrap()
}

#[test]
fn safe_html_requires_the_exact_verified_template_and_value_closure() {
    let mut fixture = Fixture::new(false).unwrap();
    root(
        &mut fixture,
        ResourceKind::Data,
        json!({"authored_html":"<strong id=\"authored\">Authored</strong>"}),
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body>{{ authored_html | safe }}</body></html>",
    );
    assert!(fixture.render().is_err());
    trust(&mut fixture);
    let rendered = fixture.render().unwrap();
    let html = &rendered
        .products
        .iter()
        .find(|p| p.destination == "index.html")
        .unwrap()
        .bytes;
    assert!(
        std::str::from_utf8(html)
            .unwrap()
            .contains("<strong id=\"authored\">Authored</strong>")
    );
    assert_eq!(
        page(&rendered).origins["/authored_html"].span.artifact_id,
        "root-context"
    );
    for mutation in 0..4 {
        let saved = fixture.config.trusted_safe_inputs.clone();
        match mutation {
            0 => {
                fixture.config.trusted_safe_inputs.pop();
            }
            1 => fixture
                .config
                .trusted_safe_inputs
                .push("root-context".into()),
            2 => fixture
                .config
                .trusted_safe_inputs
                .push("not-in-the-closure".into()),
            _ => fixture.config.trusted_safe_inputs.push("logo".into()),
        }
        assert!(fixture.render().is_err());
        fixture.config.trusted_safe_inputs = saved;
    }
    fixture
        .blobs
        .iter_mut()
        .find(|b| b.name == "root.json")
        .unwrap()
        .bytes
        .push(b' ');
    assert!(
        fixture.render().is_err(),
        "trust never bypasses exact artifact verification"
    );
}

#[test]
fn generated_root_graphics_have_no_fabricated_content_navigation() {
    let mut fixture = Fixture::new(false).unwrap();
    root(
        &mut fixture,
        ResourceKind::GeneratedData,
        json!({"signature":"<svg viewBox=\"0 0 8 8\"><path d=\"M0 0L8 8\"/></svg>","asset_versions":{"style":"abc123"}}),
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body>{{ signature | safe }}<p>{{ asset_versions.style }}</p></body></html>",
    );
    trust(&mut fixture);
    let rendered = fixture.render().unwrap();
    let page = page(&rendered);
    assert!(!page.origins.contains_key("/signature"));
    assert!(!page.origins.contains_key("/asset_versions/style"));
    assert!(
        page.elements
            .iter()
            .all(|e| e.origin.span.artifact_id != "root-context")
    );
    assert!(page.rendering.observations.iter().all(|event| {
        match event {
            template::Observation::Lookup { direct, .. }
            | template::Observation::Function { direct, .. } => direct.as_ref().is_none_or(|o| {
                o.span.artifact_id != "root-context"
                    && !o.span.artifact_id.starts_with("site-context-")
            }),
            _ => true,
        }
    }));
    let svg = page
        .navigation
        .iter()
        .find(|target| target.tag == "svg")
        .unwrap();
    assert!(svg.content.is_empty());
}

#[test]
fn root_context_cannot_replace_any_reserved_or_generated_key() {
    for key in [
        "project",
        "site",
        "page",
        "shared",
        "language",
        "languages",
        "translation_id",
        "canonical_url",
        "current_path",
        "navigation",
        "alternates",
        "assets",
        "asset_base",
        "site_root",
        "__tera_context",
    ] {
        let mut fixture = Fixture::new(false).unwrap();
        root(&mut fixture, ResourceKind::Data, json!({(key):"shadow"}));
        assert!(fixture.render().is_err(), "{key}");
    }
}

#[test]
fn complete_large_static_binding_is_declared_but_never_buffered_or_emitted()
-> regen_core::Result<()> {
    let mut fixture = Fixture::new(false).unwrap();
    inventory(
        &mut fixture,
        json!([
            {"destination":"media/movie.mp4","artifact":declared("external-movie","video/mp4",64*1024*1024)},
            {"destination":"documents/index.html","artifact":declared("external-document","text/html",128),"fragments":["section"]}
        ]),
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body><video src=\"{{ site_root }}media/movie.mp4\"></video><a href=\"{{ site_root }}documents/#section\">Document</a></body></html>",
    );
    let planned = site::plan_outputs_with(
        &fixture.config,
        &fixture.resources(),
        &site::Generation::full(&Limits::bounded()),
    )?;
    let rendered = fixture.render().unwrap();
    let declaration = rendered.report.static_inventory.as_ref().unwrap();
    assert_eq!(declaration.fulfillment, "declared_not_observed");
    assert_eq!(
        declaration.inventory.entries[0].artifact.len(),
        64 * 1024 * 1024
    );
    assert!(!rendered.products.iter().any(|p|p.destination.starts_with("media/")||p.destination.starts_with("documents/")));
    assert!(
        !rendered
            .report
            .payloads
            .iter()
            .any(|p| p.destination.starts_with("media/"))
    );
    assert_eq!(rendered.report.copies.len(), 1);
    assert_eq!(planned.len(), rendered.products.len());
    assert!(
        rendered
            .products
            .iter()
            .map(|p| p.bytes.len())
            .sum::<usize>()
            < 1024 * 1024
    );
    Ok(())
}

#[test]
fn explicitly_declared_dot_prefixed_static_paths_retain_normal_url_identity() {
    let mut fixture = Fixture::new(false).unwrap();
    inventory(
        &mut fixture,
        json!([
            {"destination":".well-known/security.txt","artifact":declared("external-security","text/plain",12)},
            {"destination":"assets/.keep","artifact":declared("external-keep","application/octet-stream",0)}
        ]),
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body><a href=\"{{ site_root }}.well-known/security.txt\">Security</a></body></html>",
    );
    let rendered = fixture.render().unwrap();
    let entries = &rendered
        .report
        .static_inventory
        .as_ref()
        .unwrap()
        .inventory
        .entries;
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.destination.as_str())
            .collect::<Vec<_>>(),
        [".well-known/security.txt", "assets/.keep"]
    );
    assert!(
        !rendered
            .products
            .iter()
            .any(|product| product.destination == ".well-known/security.txt")
    );
    for path in [
        ".well-known/../escape",
        ".well-known/./security.txt",
        ".well-known./security.txt",
        ".well-known/CON.txt",
    ] {
        let mut fixture = Fixture::new(false).unwrap();
        inventory(
            &mut fixture,
            json!([{"destination":path,"artifact":declared("external-invalid","text/plain",12)}]),
        );
        assert!(fixture.render().is_err(), "{path}");
    }
}

#[test]
fn external_inventory_cannot_collide_with_any_native_or_external_path() {
    for destinations in [
        vec!["index.html"],
        vec!["assets/logo.svg"],
        vec!["REGEN-SITE.JSON"],
        vec!["en/index.html/child"],
        vec!["static/file", "static/File"],
        vec!["../escape"],
        vec!["static", "static/file"],
    ] {
        let mut fixture = Fixture::new(false).unwrap();
        inventory(&mut fixture,json!(destinations.iter().enumerate().map(|(i,d)|json!({"destination":d,"artifact":declared(&format!("external-{i}"),"application/octet-stream",1)})).collect::<Vec<_>>()));
        assert!(
            site::plan_outputs(&fixture.config, &fixture.resources(), &Limits::bounded()).is_err()
        );
        assert!(fixture.render().is_err());
    }
}

#[test]
fn page_report_paths_share_the_complete_collision_domain_before_rendering() {
    let fixture = Fixture::new(false).unwrap();
    let id = site::page_id(&fixture.config.site_id, "home", "de");
    let destination = site::page_report_destination(&fixture.config, &id);
    for path in [
        destination.clone(),
        destination.to_ascii_uppercase(),
        "regen-site-pages".into(),
        format!("{destination}/child"),
    ] {
        let mut fixture = Fixture::new(false).unwrap();
        inventory(
            &mut fixture,
            json!([{"destination":path,"artifact":declared("external-shard-collision","application/json",1)}]),
        );
        assert!(
            site::plan_outputs(&fixture.config, &fixture.resources(), &Limits::bounded()).is_err()
        );
        assert!(fixture.render().is_err());
    }
    let mut fixture = Fixture::new(false).unwrap();
    fixture
        .config
        .pages
        .iter_mut()
        .find(|page| page.language == "de" && !page.slug.is_empty())
        .unwrap()
        .slug = "ReGen-Site-Pages/child".into();
    assert!(site::plan_outputs(&fixture.config, &fixture.resources(), &Limits::bounded()).is_err());
}

#[test]
fn serving_mount_changes_real_paths_not_canonical_identity_in_both_modes() -> regen_core::Result<()>
{
    for offline in [false, true] {
        let mut fixture = Fixture::new(offline).unwrap();
        fixture.config.mount = "study".into();
        let rendered = fixture.render().unwrap();
        assert!(
            rendered
                .products
                .iter()
                .all(|p| p.destination.starts_with("study/"))
        );
        assert!(
            rendered
                .report
                .routes
                .iter()
                .all(|r| r.url.starts_with("/guide/study/"))
        );
        assert!(
            rendered
                .report
                .routes
                .iter()
                .all(|r| !r.canonical.contains("/study/"))
        );
        let html = &rendered
            .products
            .iter()
            .find(|p| p.destination == "study/index.html")
            .unwrap()
            .bytes;
        fn image_source(node: &regen_render::html::DomNode) -> Option<&str> {
            if let regen_render::html::NodeValue::Element {
                local, attributes, ..
            } = &node.value
                && local == "img"
            {
                return attributes
                    .iter()
                    .find(|(_, key, _)| key == "src")
                    .map(|(_, _, value)| value.as_str());
            }
            node.children.iter().find_map(image_source)
        }
        let document = regen_render::html::parse(
            html,
            "mounted-page",
            &regen_render::html::ParsePolicy::document_recovery(),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(
            image_source(document.tree()),
            Some(if offline {
                "assets/logo.svg"
            } else {
                "/guide/study/assets/logo.svg"
            })
        );
        let plans = site::plan_outputs_with(
            &fixture.config,
            &fixture.resources(),
            &site::Generation::full(&Limits::bounded()),
        )?;
        assert_eq!(
            plans.iter().map(|p| &p.destination).collect::<Vec<_>>(),
            rendered
                .products
                .iter()
                .map(|p| &p.destination)
                .collect::<Vec<_>>()
        );
    }
    Ok(())
}

#[test]
fn fragments_are_validated_after_the_complete_native_page_set_exists() {
    let mut fixture = Fixture::new(false).unwrap();
    entry(
        &mut fixture,
        "<!doctype html><html><body><a href=\"{{ site_root }}en/#gr%C3%BC%C3%9Fe\">Other language</a><h1 id=\"grüße\">{{ page.title }}</h1></body></html>",
    );
    assert!(fixture.render().is_ok());
    entry(
        &mut fixture,
        "<!doctype html><html><body><a href=\"#absent\">Missing</a></body></html>",
    );
    assert!(fixture.render().is_err());
    entry(
        &mut fixture,
        "<!doctype html><html><body><a href=\"{{ site_root }}en/#absent\">Missing cross-page</a></body></html>",
    );
    assert!(fixture.render().is_err());
}

#[test]
fn parser_admits_large_literal_shapes_without_discarding_resource_limits() {
    let mut fixture = Fixture::new(false).unwrap();
    root(
        &mut fixture,
        ResourceKind::GeneratedData,
        json!({"padding":"x".repeat(300*1024),"version":"v1"}),
    );
    let source = format!(
        "<!doctype html><html><body><!--{}--><p>{{{{ version }}}}</p></body></html>",
        "x".repeat(300 * 1024)
    );
    entry(&mut fixture, &source);
    let rendered = fixture.render().unwrap();
    assert!(
        rendered
            .products
            .iter()
            .find(|p| p.destination == "index.html")
            .unwrap()
            .bytes
            .len()
            > 300 * 1024
    );
    let bytes = site_support::bytes(&fixture.config).unwrap();
    let artifact = ArtifactStorage::capture(
        "site-config",
        "configuration",
        "application/json",
        binding(site::CONFIG_ID, site::CONFIG_SCHEMA).unwrap(),
        &bytes,
    )
    .unwrap();
    let mut limits = Limits::bounded();
    limits.memory_bytes = 1024 * 1024;
    assert!(
        site::render(
            site::Resource {
                name: "site.json",
                kind: ResourceKind::Data,
                artifact: &artifact,
                bytes: &bytes
            },
            &fixture.resources(),
            &limits,
            &NeverCancel
        )
        .is_err()
    );
}

#[test]
fn ordinary_provider_preserves_generated_root_and_separate_static_custody() -> regen_core::Result<()>
{
    use regen_build::{ExecutionIdentity, ProviderRegistry};
    use regen_formats::json::Document;
    let limits = Limits::bounded();
    let package = regen_build::PackageIdentity::from_bytes(
        include_bytes!("site_composition.rs"),
        limits.stream_bytes,
        &NeverCancel,
    )?;
    site::provider::with_descriptor(
        package.sha256(),
        &["image/svg+xml"],
        |descriptor| -> regen_core::Result<()> {
            let descriptor_bytes = regen_build::descriptor_json(descriptor, limits.control_bytes)?;
            let runtime = b"synthetic source regression; no runtime qualification";
            let identity = ExecutionIdentity {
                adapter_id: "regen-site",
                version: env!("CARGO_PKG_VERSION"),
                package: &package,
                descriptor: &descriptor_bytes,
                runtime_closure: runtime,
            };
            let implementation = json!({"adapter_id":identity.adapter_id,"version":identity.version,"package_sha256":package.sha256(),"descriptor_sha256":regen_core::sha256(&descriptor_bytes),"runtime_closure":{"sha256":regen_core::sha256(runtime),"bytes":runtime.len()}});
            let mut fixture = Fixture::new(false)?;
            fixture.config.mount = "study".into();
            root(
                &mut fixture,
                ResourceKind::GeneratedData,
                json!({"graphic":"<svg><path d=\"M0 0L8 8\"/></svg>"}),
            );
            entry(
                &mut fixture,
                "<!doctype html><html><body>{{ graphic | safe }}<video src=\"{{ site_root }}media/movie.mp4\"></video></body></html>",
            );
            inventory(
                &mut fixture,
                json!([{"destination":"study/media/movie.mp4","artifact":declared("external-movie","video/mp4",64*1024*1024)}]),
            );
            trust(&mut fixture);
            let prepared = site_support::prepare(fixture, &implementation)?;
            let provider = site::provider::SiteProvider::new(descriptor)?;
            let mut registry = ProviderRegistry::default();
            registry.register(None, &provider, &identity, &limits)?;
            registry.bind_policy_bytes("site", &prepared.policy, &limits)?;
            let document = Document::parse(&prepared.plan, &limits)?;
            let reader = prepared.reader()?;
            let evaluation = regen_build::wire::with_plan(&document, |plan| {
                regen_build::evaluate(
                    plan,
                    "composed-site-regression",
                    &reader,
                    &registry,
                    &NeverCancel,
                )
            })?;
            assert_eq!(
                evaluation.generation.outputs().len(),
                prepared.destinations.len()
            );
            assert!(
                prepared
                    .destinations
                    .iter()
                    .all(|(_, path)| path.starts_with("study/") && path != "study/media/movie.mp4")
            );
            for (id, _) in &prepared.destinations {
                assert!(evaluation.generation.get(id).is_some());
            }
            Ok(())
        },
    )??;
    Ok(())
}

#[test]
fn external_fragment_and_native_artifact_identity_admission_fail_closed() {
    let mut fixture = Fixture::new(false).unwrap();
    inventory(
        &mut fixture,
        json!([{"destination":"docs/index.html","artifact":declared("external-doc","text/html",128),"fragments":["present"]}]),
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body><a href=\"{{ site_root }}docs/#absent\">Missing declared fragment</a></body></html>",
    );
    assert!(fixture.render().is_err());
    let mut fixture = Fixture::new(false).unwrap();
    inventory(
        &mut fixture,
        json!([{"destination":"media/movie.mp4","artifact":declared(&site::artifact_id("index.html"),"video/mp4",128)}]),
    );
    assert!(site::plan_outputs(&fixture.config, &fixture.resources(), &Limits::bounded()).is_err());
    assert!(fixture.render().is_err());
}

#[test]
fn same_origin_navigation_outside_the_serving_prefix_is_not_a_resource_grant() {
    let mut fixture = Fixture::new(false).unwrap();
    entry(
        &mut fixture,
        "<!doctype html><html><body><a href=\"/governance/#external\">Governance</a></body></html>",
    );
    let rendered = fixture.render().unwrap();
    let page = rendered
        .products
        .iter()
        .find(|p| p.destination == "index.html")
        .unwrap();
    assert!(
        std::str::from_utf8(&page.bytes)
            .unwrap()
            .contains("href=\"/governance/#external\"")
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body><script src=\"/global.js\"></script></body></html>",
    );
    assert!(
        fixture.render().is_err(),
        "navigation cannot admit a rendering dependency"
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body><a href=\"/guide/missing/\">Missing internal page</a></body></html>",
    );
    assert!(
        fixture.render().is_err(),
        "internal navigation still requires the complete site inventory"
    );
}

#[test]
fn explicit_serving_root_keeps_canonical_identity_and_shared_static_custody() {
    let mut fixture = Fixture::new(false).unwrap();
    let mut configuration = serde_json::to_value(&fixture.config).unwrap();
    configuration["serving_base_url"] = json!("https://example.org/");
    configuration["mount"] = json!("guide");
    fixture.config = serde_json::from_value(configuration).unwrap();
    inventory(
        &mut fixture,
        json!([
            {"destination":"assets/shell.css","artifact":declared("external-shell","text/css",128)}
        ]),
    );
    entry(
        &mut fixture,
        "<!doctype html><html><head><link rel=\"canonical\" href=\"{{ canonical_url }}\"><link rel=\"stylesheet\" href=\"/assets/shell.css\"></head><body><a href=\"/governance/#external\">Governance</a><a href=\"{{ current_path }}\">Here</a><p>{{ project.base_url }}</p></body></html>",
    );
    let rendered = fixture.render().unwrap();
    let home = rendered
        .report
        .routes
        .iter()
        .find(|r| r.language == "de" && r.translation_id == "home")
        .unwrap();
    assert_eq!(home.canonical, "https://example.org/guide/");
    assert_eq!(home.url, "/guide/");
    assert_eq!(home.destination, "guide/index.html");
    let bytes = &rendered
        .products
        .iter()
        .find(|p| p.destination == home.destination)
        .unwrap()
        .bytes;
    let html = std::str::from_utf8(bytes).unwrap();
    let document = regen_render::html::parse(
        bytes,
        "rendered-page",
        &regen_render::html::ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    fn paragraph(node: &regen_render::html::DomNode) -> Option<&str> {
        use regen_render::html::NodeValue;
        if matches!(&node.value, NodeValue::Element { local, .. } if local == "p") {
            match &node.children.first()?.value {
                NodeValue::Text { text } => Some(text),
                _ => None,
            }
        } else {
            node.children.iter().find_map(paragraph)
        }
    }
    assert_eq!(
        paragraph(document.tree()),
        Some("https://example.org/guide")
    );
    assert!(html.contains("href=\"/assets/shell.css\""));
    assert_eq!(
        rendered
            .report
            .static_inventory
            .as_ref()
            .unwrap()
            .fulfillment,
        "declared_not_observed"
    );
    assert!(
        !rendered
            .products
            .iter()
            .any(|p| p.destination == "assets/shell.css")
    );
    fixture.config.static_inventory = None;
    assert!(
        fixture.render().is_err(),
        "a serving root does not invent the global shell"
    );
    fixture.config.serving_base_url = Some("https://user@example.org/".into());
    assert!(site::plan_outputs(&fixture.config, &fixture.resources(), &Limits::bounded()).is_err());
}

#[test]
fn trusted_complete_raw_text_markup_preserves_whole_elements_not_partial_insertions() {
    let mut fixture = Fixture::new(false).unwrap();
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"><style>.mark{fill:currentColor}</style><circle class=\"mark\" cx=\"4\" cy=\"4\" r=\"3\"/></svg>";
    root(
        &mut fixture,
        ResourceKind::Data,
        json!({"artwork":svg,"css":".mark{fill:currentColor}"}),
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body>{{ artwork | safe }}</body></html>",
    );
    assert!(
        fixture.render().is_err(),
        "whole markup still needs explicit template and value trust"
    );
    trust(&mut fixture);
    let rendered = fixture.render().unwrap();
    let html = &rendered
        .products
        .iter()
        .find(|p| p.destination == "index.html")
        .unwrap()
        .bytes;
    assert!(std::str::from_utf8(html).unwrap().contains(svg));
    entry(
        &mut fixture,
        "<!doctype html><html><head><style>{{ css | safe }}</style></head><body></body></html>",
    );
    assert!(
        fixture.render().is_err(),
        "trusted values cannot interpolate into ambient raw-text context"
    );
    replace(
        &mut fixture,
        "root.json",
        serde_json::to_vec(&json!({"artwork":"<style>.mark{fill:red}"})).unwrap(),
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body>{{ artwork | safe }}</body></html>",
    );
    assert!(
        fixture.render().is_err(),
        "a raw-text expansion must include its closing element"
    );
}

#[test]
fn offline_online_counterparts_are_explicit_navigation_not_resource_permissions() {
    let mut fixture = Fixture::new(true).unwrap();
    entry(
        &mut fixture,
        "<!doctype html><html><body><a rel=\"external\" href=\"https://example.org/guide/\">Online counterpart</a></body></html>",
    );
    fixture.render().unwrap();
    for template in [
        "<!doctype html><html><body><a href=\"https://example.org/guide/\">Accidentally online</a></body></html>",
        "<!doctype html><html><body><script rel=\"external\" src=\"https://example.org/guide/runtime.js\"></script></body></html>",
        "<!doctype html><html><body><a rel=\"external\" href=\"missing/\">Still a local link</a></body></html>",
    ] {
        entry(&mut fixture, template);
        assert!(fixture.render().is_err());
    }
}

#[test]
fn data_context_is_not_limited_to_a_control_envelope() {
    let mut fixture = Fixture::new(false).unwrap();
    let text = "x".repeat(Limits::bounded().control_bytes as usize + 1);
    root(
        &mut fixture,
        ResourceKind::Data,
        json!({"large": text, "selected": "bounded result"}),
    );
    entry(
        &mut fixture,
        "<!doctype html><html><body><p>{{ selected }}</p></body></html>",
    );
    let rendered = fixture.render().unwrap();
    let html = &rendered
        .products
        .iter()
        .find(|product| product.destination == "index.html")
        .unwrap()
        .bytes;
    assert!(
        std::str::from_utf8(html)
            .unwrap()
            .contains("<p>bounded result</p>")
    );
    assert!(
        rendered
            .report
            .pages
            .iter()
            .all(|page| page.context_artifact.len() > Limits::bounded().control_bytes)
    );
    // Preserve the distinct native filter-expansion bound: before_call reserves
    // its declared fixed factor, even for a length filter with a scalar result.
    entry(
        &mut fixture,
        "<!doctype html><html><body><p>{{ large | length }}</p></body></html>",
    );
    assert!(
        matches!(fixture.render(), Err(error) if error.disposition == regen_core::contracts::Disposition::LimitExceeded)
    );
}
