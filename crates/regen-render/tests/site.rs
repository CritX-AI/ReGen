// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "site")]
mod site_support;
use regen_core::{ArtifactStorage, Error, NeverCancel, Result, contracts::Limits};
use regen_render::{
    site::{self, AdaptedOrigin, Resource, ResourceKind},
    template,
};
use site_support::{Fixture, binding};

fn output<'a>(site: &'a site::Site, path: &str) -> &'a [u8] {
    &site
        .products
        .iter()
        .find(|p| p.destination == path)
        .unwrap()
        .bytes
}
fn text_contains(node: &regen_render::html::DomNode, value: &str) -> bool {
    matches!(&node.value,regen_render::html::NodeValue::Text{text} if text.contains(value))
        || node
            .children
            .iter()
            .any(|child| text_contains(child, value))
        || node
            .template
            .as_deref()
            .is_some_and(|child| text_contains(child, value))
}
#[test]
fn multilingual_routes_canonicals_resources_and_payloads_are_deterministic() {
    let fixture = Fixture::new(false).unwrap();
    let first = fixture.render().unwrap();
    let second = fixture.render().unwrap();
    assert_eq!(
        first
            .products
            .iter()
            .map(|p| (&p.destination, p.artifact.digest()))
            .collect::<Vec<_>>(),
        second
            .products
            .iter()
            .map(|p| (&p.destination, p.artifact.digest()))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        first
            .report
            .routes
            .iter()
            .map(|r| r.destination.as_str())
            .collect::<Vec<_>>(),
        [
            "ueber-uns/index.html",
            "index.html",
            "en/about/index.html",
            "en/index.html"
        ]
    );
    let home = regen_render::html::parse(
        output(&first, "index.html"),
        "home",
        &regen_render::html::ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    for (name, value) in [
        ("href", "https://example.org/guide/"),
        ("href", "/guide/ueber-uns/"),
        ("src", "/guide/assets/logo.svg"),
        ("lang", "de"),
    ] {
        assert!(
            home.attributes
                .iter()
                .any(|a| a.normalized_name == name && a.value.as_deref() == Some(value))
        );
    }
    assert!(text_contains(home.tree(), "Grüße"));
    assert_eq!(first.products.len(), 11);
    assert_eq!(first.report.payloads.len(), 10);
    let spec =
        site::plan_outputs(&fixture.config, &fixture.resources(), &Limits::bounded()).unwrap();
    assert_eq!(
        spec.iter()
            .map(|o| (&o.destination, o.id.as_str()))
            .collect::<Vec<_>>(),
        first
            .products
            .iter()
            .map(|p| (&p.destination, p.artifact.id()))
            .collect::<Vec<_>>()
    );
    for resource in &first.report.resources {
        let original = fixture
            .blobs
            .iter()
            .find(|b| b.name == resource.logical_name)
            .unwrap();
        assert_eq!(
            resource.artifact.digest(),
            regen_core::sha256(&original.bytes)
        );
    }
}
#[test]
fn offline_packet_uses_real_relative_file_targets_and_same_canonical_identity() {
    let fixture = Fixture::new(true).unwrap();
    let site = fixture.render().unwrap();
    let nested = regen_render::html::parse(
        output(&site, "en/about/index.html"),
        "nested",
        &regen_render::html::ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    for (name, value) in [
        ("src", "../../assets/logo.svg"),
        ("href", "../../ueber-uns/index.html"),
        ("href", "https://example.org/guide/en/about/"),
    ] {
        assert!(
            nested
                .attributes
                .iter()
                .any(|a| a.normalized_name == name && a.value.as_deref() == Some(value))
        );
    }
    assert!(!nested.attributes.iter().any(|a| {
        a.normalized_name == "href"
            && a.value
                .as_deref()
                .is_some_and(|value| value.starts_with("/guide/"))
    }));
    let packet: serde_json::Value =
        serde_json::from_slice(output(&site, "offline-packet.json")).unwrap();
    assert_eq!(packet["format"], "regen.offline-packet/1");
    for entry in packet["payloads"].as_array().unwrap() {
        let path = entry["destination"].as_str().unwrap();
        assert_eq!(
            entry["artifact"]["sha256"],
            regen_core::sha256(output(&site, path))
        );
    }
}
#[test]
fn shared_locale_and_page_origins_keep_exact_original_owners_and_crlf_spans() {
    let fixture = Fixture::new(false).unwrap();
    let site = fixture.render().unwrap();
    let page = site
        .report
        .pages
        .iter()
        .find(|p| p.translation_id == "home" && p.language == "de")
        .unwrap();
    for (pointer, id) in [
        ("/site/hero", "de-site"),
        ("/shared/logo_name", "shared"),
        ("/page/title", "de-home"),
    ] {
        let origin = &page.origins[pointer];
        assert_eq!(origin.span.artifact_id, id);
        let source = fixture
            .blobs
            .iter()
            .find(|b| b.artifact.id() == id)
            .unwrap();
        assert_eq!(origin.span.sha256, regen_core::sha256(&source.bytes));
        assert!(origin.span.end <= source.bytes.len());
        assert_ne!(origin.pointer, None);
    }
    let hero = &page.origins["/site/hero"];
    let source = fixture
        .blobs
        .iter()
        .find(|b| b.artifact.id() == "de-site")
        .unwrap();
    let text = std::str::from_utf8(&source.bytes).unwrap();
    assert_eq!(
        regen_core::coordinates(
            text,
            hero.span.start as u64,
            regen_core::ColumnUnit::UnicodeScalar
        )
        .unwrap()
        .line,
        3
    );
    assert_eq!(page.origins["/site"].pointer, None);
    assert!(page.rendering.observations.iter().all(|e| match e {
        regen_render::template::Observation::Lookup {
            direct: Some(d), ..
        } => !d.span.artifact_id.starts_with("site-context-"),
        _ => true,
    }));
    assert!(
        page.elements
            .iter()
            .any(|e| e.origin.span.artifact_id == "shared-navigation")
    );
    assert!(
        page.elements
            .iter()
            .any(|e| e.origin.span.artifact_id == "shared")
    );
}
#[test]
fn correspondence_is_actual_structure_not_equal_text_or_page_fallback() {
    let site = Fixture::new(false).unwrap().render().unwrap();
    let en = site
        .report
        .pages
        .iter()
        .find(|p| p.language == "en" && p.translation_id == "home")
        .unwrap();
    let optional: Vec<_> = en
        .elements
        .iter()
        .filter(|e| e.origin.pointer.as_deref() == Some("/optional"))
        .collect();
    assert!(!optional.is_empty());
    assert!(optional.iter().all(|e| {
        e.counterparts
            .iter()
            .any(|c| c.language == "de" && !c.available && c.origins.is_empty())
    }));
    let nav = en
        .elements
        .iter()
        .find(|e| {
            e.origin.span.artifact_id == "en-site"
                && e.origin.pointer.as_deref() == Some("/nav_label")
        })
        .unwrap();
    let de = nav
        .counterparts
        .iter()
        .find(|c| c.language == "de")
        .unwrap();
    assert!(de.available);
    assert_eq!(de.origins[0].span.artifact_id, "de-site");
    assert!(en.elements.iter().all(|e| e.output_start <= e.output_end));
}
#[test]
fn complete_locales_homepages_and_portable_names_are_mandatory() {
    for mutation in 0..9 {
        let mut fixture = Fixture::new(false).unwrap();
        match mutation {
            0 => fixture.config.pages[0].language = "fr".into(),
            1 => {
                fixture.config.pages.pop();
            }
            2 => fixture.config.pages[1].slug = String::new(),
            3 => fixture.config.pages[1].slug = "EN".into(),
            4 => fixture.config.pages[1].slug = "../escape".into(),
            5 => fixture.config.pages[1].slug = "assets/logo".into(),
            6 => {
                fixture.config.pages[1].slug = "index.html/child".into();
            }
            7 => fixture.config.pages[1].translation_id = "home".into(),
            _ => fixture.config.site.default_language = "zz".into(),
        }
        assert!(fixture.render().is_err(), "mutation {mutation}");
    }
    let mut fixture = Fixture::new(false).unwrap();
    fixture.config.assets.push(site::Asset {
        resource: "logo.svg".into(),
        destination: "assets/Logo.svg".into(),
    });
    assert!(fixture.render().is_err());
}
#[test]
fn unsafe_url_configuration_and_unknown_legacy_execution_options_fail_closed() {
    for base in [
        "file:///tmp/site",
        "https://user@example.org",
        "https://example.org/../x",
        "https://example.org/%2e%2e/x",
        "https://example.org/x?query",
        "https://example.org\\x",
        "https://example.org//x",
    ] {
        let mut fixture = Fixture::new(false).unwrap();
        fixture.config.site.base_url = base.into();
        assert!(fixture.render().is_err(), "{base}");
    }
    let fixture = Fixture::new(false).unwrap();
    let mut value = serde_json::to_value(&fixture.config).unwrap();
    value["build"] = serde_json::json!({"hooks":{"pre":["sh","payload"]},"minify":true});
    assert!(
        site::Config::decode(
            &serde_json::to_vec(&value).unwrap(),
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
    let mut fixture = Fixture::new(false).unwrap();
    fixture.config.site.base_url = "https://BÜCHER.example:443/guide/".into();
    let site = fixture.render().unwrap();
    assert!(site.report.routes.iter().all(|r| {
        r.canonical
            .starts_with("https://xn--bcher-kva.example/guide/")
    }));
}
#[test]
fn rendered_blob_links_keep_their_refusal() -> Result<()> {
    for href in [
        "blob:https://example.org/guide/".to_owned(),
        format!("{}https://example.org/guide/", "blob:".repeat(10_000)),
    ] {
        let mut fixture = Fixture::new(false)?;
        let blob = fixture
            .blobs
            .iter_mut()
            .find(|blob| blob.name == "page.html")
            .ok_or_else(|| Error::missing("fixture page template"))?;
        blob.bytes = format!(r#"<a href="{href}">link</a>"#).into_bytes();
        blob.artifact = ArtifactStorage::capture(
            blob.artifact.id(),
            blob.artifact.role(),
            blob.artifact.media_type(),
            blob.artifact.profile().clone(),
            &blob.bytes,
        )?;
        assert_eq!(
            fixture
                .render()
                .err()
                .map(|error| (error.code, error.message)),
            Some((
                "site_config",
                "rendered URL is outside the explicit static site domain".to_owned()
            ))
        );
    }
    Ok(())
}
#[test]
fn missing_templates_assets_links_and_template_failure_reject_the_complete_site() {
    for mutation in 0..5 {
        let mut fixture = Fixture::new(true).unwrap();
        match mutation {
            0 => fixture.config.pages[0].template = "absent.html".into(),
            1 => {
                fixture.blobs.retain(|b| b.name != "logo.svg");
            }
            2 => {
                fixture.blobs.retain(|b| b.name != "nav.html");
            }
            3 | 4 => {
                let blob = fixture
                    .blobs
                    .iter_mut()
                    .find(|b| b.name == "page.html")
                    .unwrap();
                blob.bytes = if mutation == 3 {
                    b"{% if broken %}".to_vec()
                } else {
                    b"<a href=\"missing/index.html\">missing</a>".to_vec()
                };
                blob.artifact = ArtifactStorage::capture(
                    blob.artifact.id(),
                    blob.artifact.role(),
                    blob.artifact.media_type(),
                    blob.artifact.profile().clone(),
                    &blob.bytes,
                )
                .unwrap();
            }
            _ => unreachable!(),
        }
        assert!(fixture.render().is_err(), "mutation {mutation}");
    }
}
#[test]
fn declared_adapter_sources_remain_exact_and_distinct_from_normalized_json() {
    let mut fixture = Fixture::new(false).unwrap();
    let original = b"title: Start\r\ndescription: ''\r\n".to_vec();
    fixture
        .add(
            "original.yaml",
            "original-yaml",
            ResourceKind::Original,
            "site-original",
            (
                "application/yaml",
                binding("yaml12-core-single-string-keys", regen_core::PROFILES_BYTES).unwrap(),
            ),
            original,
        )
        .unwrap();
    fixture.config.adapted_origins.push(site::AdaptedOrigin {
        data: "de-home".into(),
        pointer: "/title".into(),
        source: "original.yaml".into(),
        start: 7,
        end: 12,
        source_pointer: None,
        adapter: binding(
            "selected-test-normalization",
            b"explicit test adapter mapping",
        )
        .unwrap(),
    });
    let site = fixture.render().unwrap();
    let page = site
        .report
        .pages
        .iter()
        .find(|p| p.language == "de" && p.translation_id == "home")
        .unwrap();
    let origin = &page.origins["/page/title"];
    assert_eq!(origin.span.artifact_id, "original-yaml");
    assert_eq!(origin.span.start, 7);
    assert_eq!(origin.pointer, None);
    assert_eq!(origin.basis, "adapter_declared");
    assert!(
        page.elements
            .iter()
            .any(|e| e.origin.span.artifact_id == "original-yaml")
    );
}
#[test]
fn cancellation_limits_and_changed_captured_bytes_never_return_partial_success() {
    struct Cancel;
    impl regen_core::Cancellation for Cancel {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    let fixture = Fixture::new(false).unwrap();
    let bytes = site_support::bytes(&fixture.config).unwrap();
    let metadata = ArtifactStorage::capture(
        "site-config",
        "configuration",
        "application/json",
        binding(site::CONFIG_ID, site::CONFIG_SCHEMA).unwrap(),
        &bytes,
    )
    .unwrap();
    let config = || Resource {
        name: "site.json",
        kind: ResourceKind::Data,
        artifact: &metadata,
        bytes: &bytes,
    };
    assert!(site::render(config(), &fixture.resources(), &Limits::bounded(), &Cancel).is_err());
    let mut limits = Limits::bounded();
    limits.outputs = 2;
    assert!(site::render(config(), &fixture.resources(), &limits, &NeverCancel).is_err());
    let mut broken = Fixture::new(false).unwrap();
    broken.blobs[0].bytes.push(b' ');
    assert!(broken.render().is_err());
}
#[test]
fn ordinary_registry_accepts_full_generation_before_host_installation() -> Result<()> {
    use regen_build::{ExecutionIdentity, ProviderRegistry};
    use regen_formats::json::Document;
    let limits = Limits::bounded();
    let package = regen_build::PackageIdentity::from_bytes(
        include_bytes!("site.rs"),
        limits.stream_bytes,
        &NeverCancel,
    )?;
    site::provider::with_descriptor(
        package.sha256(),
        &["image/svg+xml"],
        |descriptor| -> Result<()> {
            let descriptor_bytes = regen_build::descriptor_json(descriptor, limits.control_bytes)?;
            let runtime = b"source regression; native runtime custody not qualified";
            let identity = ExecutionIdentity {
                adapter_id: "regen-site",
                version: env!("CARGO_PKG_VERSION"),
                package: &package,
                descriptor: &descriptor_bytes,
                runtime_closure: runtime,
            };
            let implementation = serde_json::json!({"adapter_id":identity.adapter_id,"version":identity.version,"package_sha256":package.sha256(),"descriptor_sha256":regen_core::sha256(&descriptor_bytes),"runtime_closure":{"sha256":regen_core::sha256(runtime),"bytes":runtime.len()}});
            let prepared = site_support::prepare(Fixture::new(true)?, &implementation)?;
            let provider = site::provider::SiteProvider::new(descriptor)?;
            let mut registry = ProviderRegistry::default();
            registry.register(None, &provider, &identity, &limits)?;
            registry.bind_policy_bytes("site", &prepared.policy, &limits)?;
            let document = Document::parse(&prepared.plan, &limits)?;
            let reader = prepared.reader()?;
            let evaluation = regen_build::wire::with_plan(&document, |plan| {
                regen_build::evaluate(plan, "site-regression", &reader, &registry, &NeverCancel)
            })?;
            assert_eq!(
                evaluation.generation.outputs().len(),
                prepared.destinations.len()
            );
            for (id, _) in prepared.destinations {
                assert!(evaluation.generation.get(&id).is_some());
            }
            Ok(())
        },
    )??;
    Ok(())
}
#[test]
fn actual_template_failure_and_invalid_site_attempts_preserve_installed_last_good() -> Result<()> {
    use regen_build::{
        ExecutionIdentity, ProviderRegistry,
        host::{HostRoot, RecoveryAction},
    };
    use regen_formats::json::Document;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Directory(std::path::PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let root = Directory(std::env::temp_dir().join(format!(
        "regen-site-preservation-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    fs::create_dir(&root.0).unwrap();
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    let package = regen_build::PackageIdentity::from_bytes(
        include_bytes!("site.rs"),
        limits.stream_bytes,
        &NeverCancel,
    )?;
    site::provider::with_descriptor(
        package.sha256(),
        &["image/svg+xml"],
        |descriptor| -> Result<()> {
            let descriptor_bytes = regen_build::descriptor_json(descriptor, limits.control_bytes)?;
            let runtime = b"source regression; native runtime custody not qualified";
            let identity = ExecutionIdentity {
                adapter_id: "regen-site",
                version: env!("CARGO_PKG_VERSION"),
                package: &package,
                descriptor: &descriptor_bytes,
                runtime_closure: runtime,
            };
            let implementation = serde_json::json!({"adapter_id":identity.adapter_id,"version":identity.version,"package_sha256":package.sha256(),"descriptor_sha256":regen_core::sha256(&descriptor_bytes),"runtime_closure":{"sha256":regen_core::sha256(runtime),"bytes":runtime.len()}});
            let provider = site::provider::SiteProvider::new(descriptor)?;
            let evaluate = |prepared: &site_support::Prepared| {
                let mut registry = ProviderRegistry::default();
                registry.register(None, &provider, &identity, &limits)?;
                registry.bind_policy_bytes("site", &prepared.policy, &limits)?;
                let document = Document::parse(&prepared.plan, &limits)?;
                let reader = prepared.reader()?;
                regen_build::wire::with_plan(&document, |plan| {
                    regen_build::evaluate(plan, "last-good-site", &reader, &registry, &NeverCancel)
                })
            };
            let prepared = site_support::prepare(Fixture::new(true)?, &implementation)?;
            let accepted = evaluate(&prepared)?;
            host.install(
                &accepted.generation,
                &prepared.destinations,
                "site",
                &limits,
            )?;
            host.recover("site", RecoveryAction::Cleanup, &limits)?;
            let before = fs::read(root.0.join("site/index.html")).unwrap();
            for mutation in 0..5 {
                let mut fixture = Fixture::new(true)?;
                match mutation {
                    0 => {
                        let blob = fixture
                            .blobs
                            .iter_mut()
                            .find(|b| b.name == "page.html")
                            .unwrap();
                        blob.bytes = b"{% if broken %}".to_vec();
                        blob.artifact = ArtifactStorage::capture(
                            blob.artifact.id(),
                            blob.artifact.role(),
                            blob.artifact.media_type(),
                            blob.artifact.profile().clone(),
                            &blob.bytes,
                        )?;
                    }
                    1 => fixture.config.pages[0].language = "fr".into(),
                    2 => fixture.config.pages[1].slug = "EN".into(),
                    3 => fixture.config.pages[1].slug = "../outside".into(),
                    _ => {
                        fixture.blobs.retain(|b| b.name != "nav.html");
                    }
                }
                let result = site_support::prepare(fixture, &implementation)
                    .and_then(|prepared| evaluate(&prepared));
                assert!(result.is_err(), "mutation {mutation}");
                assert_eq!(before, fs::read(root.0.join("site/index.html")).unwrap());
            }
            Ok(())
        },
    )??;
    Ok(())
}
#[test]
fn logical_identity_is_site_scoped_and_missing_structure_has_no_target_ids() {
    let fixture = Fixture::new(false).unwrap();
    let first = fixture.render().unwrap();
    let mut changed = Fixture::new(false).unwrap();
    changed.config.pages[1].slug = "kontakt".into();
    let second = changed.render().unwrap();
    for page in &first.report.pages {
        let other = second
            .report
            .pages
            .iter()
            .find(|p| p.translation_id == page.translation_id && p.language == page.language)
            .unwrap();
        assert_eq!(page.id, other.id);
        assert_eq!(
            page.id,
            site::page_id(
                &fixture.config.site_id,
                &page.translation_id,
                &page.language
            )
        );
        assert_ne!(
            page.id,
            site::page_id("other-guide", &page.translation_id, &page.language)
        );
        for element in &page.elements {
            for counterpart in &element.counterparts {
                if counterpart.available {
                    assert!(
                        counterpart.element_id.is_some()
                            && counterpart.page_id.is_some()
                            && counterpart.destination.is_some()
                    );
                } else {
                    assert!(
                        counterpart.element_id.is_none()
                            && counterpart.page_id.is_none()
                            && counterpart.destination.is_none()
                            && counterpart.origins.is_empty()
                    );
                }
            }
        }
    }
}
#[test]
fn static_copy_keeps_selected_original_profile_without_claiming_its_grammar() {
    let mut fixture = Fixture::new(true).unwrap();
    let blob = fixture
        .blobs
        .iter_mut()
        .find(|b| b.name == "logo.svg")
        .unwrap();
    let selected = binding(
        "user-selected-binary-profile",
        b"explicit user adapter binary profile",
    )
    .unwrap();
    blob.artifact = ArtifactStorage::capture(
        "logo",
        "site-asset",
        "application/vnd.example.field-guide",
        selected.clone(),
        &blob.bytes,
    )
    .unwrap();
    let site = fixture.render().unwrap();
    let copy = &site.report.copies[0];
    assert_eq!(copy.source.profile(), &selected);
    assert_eq!(
        copy.output.profile().id(),
        "asset-inventory-and-opaque-copy"
    );
    assert_eq!(copy.source.digest(), copy.output.digest());
    assert_eq!(
        copy.output.media_type(),
        "application/vnd.example.field-guide"
    );
    site::provider::with_descriptor(
        &regen_core::sha256(b"observed test package"),
        &["application/vnd.example.field-guide"],
        |descriptor| {
            assert!(
                descriptor
                    .operations
                    .iter()
                    .find(|op| *op.operation == regen_core::contracts::Operation::Render)
                    .unwrap()
                    .outputs
                    .iter()
                    .any(|media| media.media_type == "application/vnd.example.field-guide")
            );
        },
    )
    .unwrap();
}
#[test]
fn equal_visible_text_of_different_typed_values_is_not_a_correspondence() {
    let mut fixture = Fixture::new(false).unwrap();
    for (name, bytes) in [
        (
            "de-home",
            br#"{"title":"Start","description":"","optional":"5"}"#.as_slice(),
        ),
        (
            "en-home",
            br#"{"title":"Home","description":"","optional":5}"#,
        ),
    ] {
        let blob = fixture.blobs.iter_mut().find(|b| b.name == name).unwrap();
        blob.bytes = bytes.to_vec();
        blob.artifact = ArtifactStorage::capture(
            blob.artifact.id(),
            blob.artifact.role(),
            blob.artifact.media_type(),
            blob.artifact.profile().clone(),
            &blob.bytes,
        )
        .unwrap();
    }
    let site = fixture.render().unwrap();
    for page in site
        .report
        .pages
        .iter()
        .filter(|p| p.translation_id == "home")
    {
        let values: Vec<_> = page
            .elements
            .iter()
            .filter(|e| e.origin.pointer.as_deref() == Some("/optional"))
            .collect();
        assert!(!values.is_empty());
        assert!(values.iter().all(|e| {
            e.counterparts
                .iter()
                .filter(|c| c.language != page.language)
                .all(|c| !c.available && c.origins.is_empty())
        }));
        let navigation = page
            .origins
            .iter()
            .find(|(pointer, origin)| {
                pointer.starts_with("/navigation/") && origin.span.artifact_id.ends_with("-about")
            })
            .unwrap();
        assert_eq!(navigation.1.pointer.as_deref(), Some("/title"));
        assert_ne!(
            navigation.1.span.artifact_id,
            format!("{}-home", page.language)
        );
    }
}
#[test]
fn declared_adapter_root_is_retained_but_never_promoted_to_navigation() {
    let mut fixture = Fixture::new(false).unwrap();
    let bytes = fixture
        .blobs
        .iter()
        .find(|b| b.name == "de-home")
        .unwrap()
        .bytes
        .clone();
    let length = bytes.len();
    fixture
        .add(
            "retained-root.json",
            "retained-root",
            ResourceKind::Original,
            "site-original",
            (
                "application/json",
                binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES).unwrap(),
            ),
            bytes,
        )
        .unwrap();
    fixture.config.adapted_origins.push(AdaptedOrigin {
        data: "de-home".into(),
        pointer: String::new(),
        source: "retained-root.json".into(),
        source_pointer: None,
        start: 0,
        end: length,
        adapter: binding(
            "declared-json-identity-adapter",
            b"explicit original JSON root declaration",
        )
        .unwrap(),
    });
    let site = fixture.render().unwrap();
    let page = site
        .report
        .pages
        .iter()
        .find(|p| p.language == "de" && p.translation_id == "home")
        .unwrap();
    assert_eq!(page.origins["/page"].span.artifact_id, "retained-root");
    assert!(page.origins["/page"].pointer.is_none());
    assert!(
        page.elements
            .iter()
            .all(|e| e.origin.span.artifact_id != "retained-root")
    );
    assert!(page.rendering.observations.iter().all(|event| {
        match event {
            template::Observation::Lookup { direct, .. }
            | template::Observation::Function { direct, .. } => direct
                .as_ref()
                .is_none_or(|o| o.span.artifact_id != "retained-root"),
            _ => true,
        }
    }));
}

#[test]
fn index_binds_complete_native_page_bodies_and_predeclares_every_report() {
    for mount in ["", "study/nested"] {
        let mut fixture = Fixture::new(false).unwrap();
        fixture.config.mount = mount.into();
        let built = fixture.render().unwrap();
        let root = if mount.is_empty() {
            "regen-site.json".into()
        } else {
            format!("{mount}/regen-site.json")
        };
        let index: serde_json::Value = serde_json::from_slice(output(&built, &root)).unwrap();
        assert!(index.get("pages").is_none());
        let entries = index["page_reports"].as_array().unwrap();
        assert_eq!(entries.len(), built.report.pages.len());
        let planned =
            site::plan_outputs(&fixture.config, &fixture.resources(), &Limits::bounded()).unwrap();
        assert_eq!(
            planned.iter().filter(|output| output.report).count(),
            entries.len() + 1
        );
        for entry in entries {
            let id = entry["id"].as_str().unwrap();
            let native = built
                .report
                .pages
                .iter()
                .find(|page| page.id == id)
                .unwrap();
            let destination = entry["report"]["destination"].as_str().unwrap();
            assert_eq!(
                destination,
                site::page_report_destination(&fixture.config, id)
            );
            let product = built
                .products
                .iter()
                .find(|product| product.destination == destination)
                .unwrap();
            assert_eq!(product.artifact.profile(), &site::profile().unwrap());
            assert_eq!(
                entry["report"]["artifact"],
                serde_json::to_value(&product.artifact).unwrap()
            );
            assert_eq!(
                product.artifact.digest(),
                regen_core::sha256(&product.bytes)
            );
            assert_eq!(product.artifact.len(), product.bytes.len() as u64);
            assert!(
                index["payloads"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|payload| payload == &entry["report"])
            );
            let body = site::page_report::decode(&product.bytes, &Limits::bounded()).unwrap();
            assert_eq!(body["format"], site::page_report::FORMAT);
            assert_eq!(
                body["generation"],
                serde_json::json!({"mode":"full","omitted":[]})
            );
            assert_eq!(body["site_id"], index["site_id"]);
            assert_eq!(body["configuration"], index["configuration"]);
            // Complete observations, original origins, navigation and counterparts:
            // compare the entire unchanged native PageRecord, not selected fields.
            assert_eq!(body["page"], serde_json::to_value(native).unwrap());
            let sources = native
                .elements
                .iter()
                .map(|element| element.origin.span.artifact_id.as_str())
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(entry["source_ids"], serde_json::json!(sources));
        }
        assert!(
            !index["payloads"]
                .as_array()
                .unwrap()
                .iter()
                .any(|payload| payload["destination"] == root)
        );
        let reports = built
            .products
            .iter()
            .filter(|product| product.artifact.profile() == &site::profile().unwrap())
            .map(|product| product.bytes.len() as u64)
            .sum::<u64>();
        // The index records its own limits, so its length follows their spelling:
        // the exact byte boundary is asserted by the capacity test below.
        let mut limits = Limits::bounded();
        limits.report_bytes = reports - 64;
        let bytes = site_support::bytes(&fixture.config).unwrap();
        let configuration = ArtifactStorage::capture(
            "site-config",
            "configuration",
            "application/json",
            binding(site::CONFIG_ID, site::CONFIG_SCHEMA).unwrap(),
            &bytes,
        )
        .unwrap();
        assert!(
            site::render(
                Resource {
                    name: "site.json",
                    kind: ResourceKind::Data,
                    artifact: &configuration,
                    bytes: &bytes
                },
                &fixture.resources(),
                &limits,
                &NeverCancel
            )
            .is_err()
        );
    }
}

fn generate(fixture: &Fixture, generation: &site::Generation) -> regen_core::Result<site::Site> {
    let bytes = site_support::bytes(&fixture.config).unwrap();
    let configuration = ArtifactStorage::capture(
        "site-config",
        "configuration",
        "application/json",
        binding(site::CONFIG_ID, site::CONFIG_SCHEMA).unwrap(),
        &bytes,
    )
    .unwrap();
    site::render_with(
        Resource {
            name: "site.json",
            kind: ResourceKind::Data,
            artifact: &configuration,
            bytes: &bytes,
        },
        &fixture.resources(),
        generation,
        &NeverCancel,
    )
}

#[test]
fn own_counterparts_are_written_once_and_restored_exactly() {
    let fixture = Fixture::new(false).unwrap();
    let built = fixture.render().unwrap();
    let mut own = 0;
    for entry in &built.report.page_reports {
        let native = built
            .report
            .pages
            .iter()
            .find(|page| page.id == entry.id)
            .unwrap();
        let wire: serde_json::Value =
            serde_json::from_slice(output(&built, &entry.report.destination)).unwrap();
        let strings = wire["strings"].as_array().unwrap();
        for (element, encoded) in native
            .elements
            .iter()
            .zip(wire["page"]["elements"].as_array().unwrap())
        {
            let encoded = encoded["counterparts"].as_array().unwrap();
            assert_eq!(encoded.len(), element.counterparts.len());
            for (counterpart, encoded) in element.counterparts.iter().zip(encoded) {
                // Exactly the element's own page and language is a bare language index.
                let expected = counterpart.available
                    && counterpart.language == native.language
                    && counterpart.page_id.as_deref() == Some(native.id.as_str())
                    && counterpart.element_id.as_deref() == Some(element.id.as_str());
                assert_eq!(encoded.is_u64(), expected);
                if expected {
                    own += 1;
                    assert_eq!(
                        strings[encoded.as_u64().unwrap() as usize],
                        native.language.as_str()
                    );
                }
            }
        }
        // The decoded projection is the complete native record, own counterparts included.
        let decoded = site::page_report::decode(
            output(&built, &entry.report.destination),
            &Limits::bounded(),
        )
        .unwrap();
        assert_eq!(decoded["page"], serde_json::to_value(native).unwrap());
        // An own counterpart naming another language is refused, not repaired.
        let mut changed = wire.clone();
        let position = changed["page"]["elements"]
            .as_array()
            .unwrap()
            .iter()
            .position(|element| {
                element["counterparts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(serde_json::Value::is_u64)
            });
        if let Some(position) = position {
            let other = strings
                .iter()
                .position(|value| value.as_str().is_some_and(|value| value != native.language))
                .unwrap();
            let slot = changed["page"]["elements"][position]["counterparts"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|value| value.is_u64())
                .unwrap();
            *slot = serde_json::json!(other);
            assert!(
                site::page_report::decode(
                    &serde_json::to_vec(&changed).unwrap(),
                    &Limits::bounded()
                )
                .is_err()
            );
        }
    }
    assert!(own > 0, "fixture exercises own counterparts");
}

#[test]
fn tailored_modes_declare_their_omissions_and_keep_pages_and_source_maps() {
    use site::{Generation, GenerationMode, SiteCapacity};
    let fixture = Fixture::new(false).unwrap();
    let full = generate(
        &fixture,
        &Generation::select(SiteCapacity::BoundedV1, GenerationMode::Full),
    )
    .unwrap();
    let index = |built: &site::Site| -> serde_json::Value {
        serde_json::from_slice(output(built, "regen-site.json")).unwrap()
    };
    assert_eq!(index(&full)["format"], site::REPORT_FORMAT);
    assert_eq!(
        index(&full)["generation"]["capacity"],
        "regen.site-capacity.bounded/1"
    );
    assert_eq!(
        index(&full)["generation"]["limits"],
        serde_json::to_value(Limits::bounded()).unwrap()
    );
    assert_eq!(index(&full)["generation"]["mode"], "full");
    assert_eq!(index(&full)["generation"]["omitted"], serde_json::json!([]));
    assert!(
        !full
            .products
            .iter()
            .any(|product| product.destination == site::TAILORED_MARKER)
    );
    assert!(full.products.iter().all(|product| {
        !String::from_utf8_lossy(&product.bytes).contains("regen-tailored-build/1")
    }));
    for mode in [GenerationMode::Dev, GenerationMode::Quick] {
        let generation = Generation::select(SiteCapacity::BoundedV1, mode);
        let built = generate(&fixture, &generation).unwrap();
        let planned =
            site::plan_outputs_with(&fixture.config, &fixture.resources(), &generation).unwrap();
        assert_eq!(
            planned
                .iter()
                .map(|output| output.destination.as_str())
                .collect::<Vec<_>>(),
            built
                .products
                .iter()
                .map(|product| product.destination.as_str())
                .collect::<Vec<_>>()
        );
        let root = index(&built);
        assert_eq!(root["generation"]["mode"], mode.name());
        assert_eq!(
            root["generation"]["omitted"],
            serde_json::json!(mode.omitted())
        );
        assert!(!mode.omitted().is_empty());
        // Reader-visible statement at the mount root, and in every page.
        let notice = String::from_utf8(output(&built, site::TAILORED_MARKER).to_vec()).unwrap();
        assert!(
            notice.starts_with(&format!("ReGen tailored build: mode {}\n", mode.name()))
                && notice.contains("must not be verified")
        );
        let comment = format!("{}{}-->", site::TAILORED_COMMENT, mode.name());
        let statement = String::from_utf8(site::tailored_banner(mode)).unwrap();
        assert!(
            statement.starts_with(&format!(
                "<div {}=\"{}\" ",
                site::TAILORED_ATTRIBUTE,
                mode.name()
            )) && statement.contains("not a complete build")
                && !statement.contains("<script")
                && statement.contains("position:fixed")
        );
        let before_binding = |page: &[u8]| -> String {
            std::str::from_utf8(page)
                .unwrap()
                .rsplit_once("<!--regen-source-binding/1 ")
                .unwrap()
                .0
                .to_owned()
        };
        for page in &full.report.pages {
            let complete = output(&full, &page.destination);
            let tailored = output(&built, &page.destination);
            let text = std::str::from_utf8(tailored).unwrap();
            // The same escaped page bytes. One fixed visible statement is the last
            // element of the body, and a trailing comment follows the source binding,
            // which binds this build's own page bytes.
            assert_eq!(text.matches(&statement).count(), 1);
            assert!(text.contains(&format!(
                "{statement}</body></html><!--regen-source-binding/1 "
            )));
            assert_eq!(
                before_binding(tailored).replacen(&statement, "", 1),
                before_binding(complete)
            );
            assert!(text.ends_with(&format!("regen-site.json-->{comment}")));
            assert!(
                !std::str::from_utf8(complete)
                    .unwrap()
                    .contains(site::TAILORED_ATTRIBUTE)
            );
        }
        for product in full
            .products
            .iter()
            .filter(|product| product.artifact.profile() != &site::profile().unwrap())
        {
            if !full
                .report
                .pages
                .iter()
                .any(|page| page.destination == product.destination)
                && product.destination != "offline-packet.json"
            {
                assert_eq!(
                    output(&built, &product.destination),
                    product.bytes,
                    "{}",
                    product.destination
                );
            }
        }
        if mode == GenerationMode::Quick {
            assert!(
                built.report.page_reports.is_empty()
                    && root["page_reports"].as_array().unwrap().is_empty()
            );
            assert!(
                !built
                    .products
                    .iter()
                    .any(|product| product.destination.starts_with("regen-site-pages/"))
            );
            assert!(
                built
                    .report
                    .pages
                    .iter()
                    .all(|page| page.elements.is_empty() && page.rendering.observations.is_empty())
            );
            continue;
        }
        assert_eq!(
            built.report.page_reports.len(),
            full.report.page_reports.len()
        );
        for entry in &built.report.page_reports {
            let complete = full
                .report
                .pages
                .iter()
                .find(|page| page.id == entry.id)
                .unwrap();
            let bytes = output(&built, &entry.report.destination);
            let body = site::page_report::decode(bytes, &Limits::bounded()).unwrap();
            assert_eq!(
                body["generation"],
                serde_json::json!({"mode":"dev","omitted":["page.rendering.observations"]})
            );
            assert!(body["page"]["rendering"]["observations"].is_null());
            // Everything an editor maps a page back to its source with is the full build's.
            let expected = serde_json::to_value(complete).unwrap();
            // Element identities, origins and exact output ranges are unchanged.
            for key in [
                "id",
                "translation_id",
                "language",
                "destination",
                "context_artifact",
                "origins",
                "elements",
            ] {
                assert_eq!(body["page"][key], expected[key], "{key}");
            }
            // No DOM path changes: the statement is one more, last, body child
            // that names no content, text or template source.
            let mut navigation = body["page"]["navigation"].as_array().unwrap().clone();
            let complete_navigation = expected["navigation"].as_array().unwrap();
            let added = navigation
                .iter()
                .position(|target| !complete_navigation.contains(target))
                .unwrap();
            let target = navigation.remove(added);
            assert_eq!(target["tag"], "div");
            for key in ["content", "text", "template"] {
                assert_eq!(target[key], serde_json::json!([]), "{key}");
            }
            assert_eq!(&navigation, complete_navigation);
            // The page carries one more trailing comment, so its DOM binding is its own.
            assert!(regen_core::valid_digest(
                body["page"]["dom_sha256"].as_str().unwrap()
            ));
            assert_ne!(body["page"]["dom_sha256"], expected["dom_sha256"]);
            assert!(bytes.len() < output(&full, &entry.report.destination).len());
            // The declared mode and the trace must agree in both directions.
            let wire: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            for change in [
                (|body: &mut serde_json::Value| {
                    body["page"]["rendering"]["observations"] = serde_json::json!([])
                }) as fn(&mut serde_json::Value),
                |body| body["generation"]["mode"] = "full".into(),
                |body| body["generation"]["omitted"] = serde_json::json!([]),
                |body| body["generation"]["mode"] = "quick".into(),
                |body| body["generation"]["mode"] = "fast".into(),
                |body| body["generation"]["trusted"] = true.into(),
                |body| {
                    body.as_object_mut().unwrap().remove("generation");
                },
            ] {
                let mut changed = wire.clone();
                change(&mut changed);
                assert!(
                    site::page_report::decode(
                        &serde_json::to_vec(&changed).unwrap(),
                        &Limits::bounded()
                    )
                    .is_err()
                );
            }
        }
        let wire: serde_json::Value = serde_json::from_slice(output(
            &full,
            &full.report.page_reports[0].report.destination,
        ))
        .unwrap();
        let mut changed = wire.clone();
        changed["page"]["rendering"]["observations"] = serde_json::Value::Null;
        assert!(
            site::page_report::decode(&serde_json::to_vec(&changed).unwrap(), &Limits::bounded())
                .is_err()
        );
    }
}

#[test]
fn tailored_statement_is_a_body_element_or_the_build_is_refused() {
    use site::{Generation, GenerationMode, SiteCapacity};
    let variant = |change: &dyn Fn(String) -> String| {
        let mut fixture = Fixture::new(false).unwrap();
        let position = fixture
            .blobs
            .iter()
            .position(|blob| blob.name == "base.html")
            .unwrap();
        let base = String::from_utf8(fixture.blobs.remove(position).bytes).unwrap();
        fixture
            .add(
                "base.html",
                "base-template",
                ResourceKind::Template,
                "template",
                (
                    "text/x-tera",
                    binding("tera-pinned-renderer", regen_core::PROFILES_BYTES).unwrap(),
                ),
                change(base).into_bytes(),
            )
            .unwrap();
        fixture
    };
    for mode in [GenerationMode::Dev, GenerationMode::Quick] {
        let generation = Generation::select(SiteCapacity::BoundedV1, mode);
        let statement = String::from_utf8(site::tailored_banner(mode)).unwrap();
        // Optional end tags: the statement still closes the open body.
        for (change, tail) in [
            (
                (|base: String| base.replace("</body></html>", "</html>")) as fn(String) -> String,
                "</html><!--regen-source-binding/1 ",
            ),
            (
                |base| base.replace("</body></html>", ""),
                "<!--regen-source-binding/1 ",
            ),
            // A commented-out body end is not the body end.
            (
                |base| base.replace("</body></html>", "</body><!-- </body> --></html>"),
                "</body><!-- </body> --></html><!--regen-source-binding/1 ",
            ),
        ] {
            let fixture = variant(&change);
            let complete = fixture.render().unwrap();
            match generate(&fixture, &generation) {
                Ok(built) => {
                    for page in &complete.report.pages {
                        let text = std::str::from_utf8(output(&built, &page.destination)).unwrap();
                        assert_eq!(text.matches(&statement).count(), 1);
                        assert!(text.contains(&format!("{statement}{tail}")), "{tail}");
                    }
                }
                // Never silently a page without its visible statement.
                Err(error) => assert!(
                    error.message.contains("tailored build statement"),
                    "{}",
                    error.message
                ),
            }
        }
        // Text that merely spells a body end is not the body: the statement would
        // be text, so the tailored build is refused; the complete build is unaffected.
        let fixture =
            variant(&|base| base.replace("</body></html>", "<textarea></body></textarea>"));
        assert!(
            generate(&fixture, &generation)
                .err()
                .unwrap()
                .message
                .contains("tailored build statement")
        );
        assert!(fixture.render().is_ok());
    }
}

#[test]
fn named_capacity_is_recorded_and_bounds_reports_on_both_sides() {
    use site::{Generation, GenerationMode, SiteCapacity};
    let fixture = Fixture::new(false).unwrap();
    let reports = |built: &site::Site| {
        built
            .products
            .iter()
            .filter(|product| product.artifact.profile() == &site::profile().unwrap())
            .map(|product| product.bytes.len() as u64)
            .sum::<u64>()
    };
    let capacity = |built: &site::Site| -> serde_json::Value {
        serde_json::from_slice::<serde_json::Value>(output(built,"regen-site.json")).unwrap()["generation"]["capacity"].clone()
    };
    let bounded = generate(
        &fixture,
        &Generation::select(SiteCapacity::BoundedV1, GenerationMode::Full),
    )
    .unwrap();
    let large = generate(
        &fixture,
        &Generation::select(SiteCapacity::LargeV1, GenerationMode::Full),
    )
    .unwrap();
    assert_eq!(capacity(&bounded), "regen.site-capacity.bounded/1");
    assert_eq!(capacity(&large), "regen.site-capacity.large/1");
    // Explicit unnamed limits remain a valid library selection and are recorded
    // exactly. The smallest admitted aggregate is filled to the byte; one byte
    // less is refused.
    let total = reports(&bounded);
    let at = |report_bytes: u64| {
        let mut limits = Limits::bounded();
        limits.report_bytes = report_bytes;
        generate(&fixture, &Generation::full(&limits))
    };
    let smallest = (total - 64..=total)
        .find(|limit| at(*limit).is_ok())
        .expect("an exact admitted aggregate");
    let built = at(smallest).unwrap();
    assert_eq!(reports(&built), smallest);
    let recorded: serde_json::Value =
        serde_json::from_slice(output(&built, "regen-site.json")).unwrap();
    assert!(recorded["generation"]["capacity"].is_null());
    assert_eq!(recorded["generation"]["limits"]["report_bytes"], smallest);
    assert_eq!(
        at(smallest - 1).err().unwrap().disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
    let mut under = Limits::bounded();
    under.report_bytes = reports(&bounded) / 2;
    let refused = generate(&fixture, &Generation::full(&under)).err().unwrap();
    assert_eq!(
        refused.disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
    // A dev build fits where the complete trace does not.
    let dev = generate(
        &fixture,
        &Generation {
            limits: under,
            mode: GenerationMode::Dev,
        },
    );
    let quick = generate(
        &fixture,
        &Generation {
            limits: under,
            mode: GenerationMode::Quick,
        },
    )
    .unwrap();
    assert!(reports(&quick) < under.report_bytes);
    if let Ok(dev) = dev {
        assert!(reports(&dev) <= under.report_bytes);
    }
    // The in-memory product share of the selection bounds all products together.
    let products = bounded
        .products
        .iter()
        .map(|product| product.bytes.len() as u64)
        .sum::<u64>();
    let mut narrow = Limits::bounded();
    narrow.memory_bytes = (products - 1) * 8;
    assert_eq!(
        generate(&fixture, &Generation::full(&narrow))
            .err()
            .unwrap()
            .disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
    // Above the largest named capacity nothing is admitted.
    let mut beyond = SiteCapacity::LargeV1.limits();
    beyond.report_bytes += 1;
    assert_eq!(
        generate(&fixture, &Generation::full(&beyond))
            .err()
            .unwrap()
            .disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
    let mut beyond = SiteCapacity::LargeV1.limits();
    beyond.memory_bytes += 1;
    assert!(generate(&fixture, &Generation::full(&beyond)).is_err());
}

#[test]
fn page_report_tables_reject_invalid_references_and_bounded_expansion() {
    let fixture = Fixture::new(false).unwrap();
    let built = fixture.render().unwrap();
    let destination = &built.report.page_reports[0].report.destination;
    let bytes = output(&built, destination);
    let original: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    for pointer in [
        "/spans/0/0",
        "/origins/0/0",
        "/origins/0/1",
        "/page/elements/0/id",
        "/page/elements/0/origin",
    ] {
        for invalid in [
            serde_json::json!(-1),
            serde_json::json!(65536),
            serde_json::Value::Null,
        ] {
            let mut body = original.clone();
            *body
                .pointer_mut(pointer)
                .expect("native fixture table reference") = invalid;
            let bytes = serde_json::to_vec(&body).unwrap();
            assert!(
                site::page_report::decode(&bytes, &Limits::bounded()).is_err(),
                "{pointer}"
            );
        }
    }
    let mut body = original;
    body["origins"][0][2] = serde_json::Value::String(format!("/{}", "p".repeat(32_768)));
    let mut element = body["page"]["elements"][0].clone();
    element["origin"] = serde_json::json!(0);
    body["page"]["elements"] = serde_json::json!(vec![element; 1024]);
    let bytes = serde_json::to_vec(&body).unwrap();
    let mut limits = Limits::bounded();
    limits.memory_bytes = 8 * 1024 * 1024;
    assert!((bytes.len() as u64) < limits.report_bytes);
    assert_eq!(
        site::page_report::decode(&bytes, &limits)
            .unwrap_err()
            .disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
}

#[test]
fn deployment_navigation_never_fabricates_resources_or_weakens_offline_closure() {
    fn selected(markup: &str) -> Fixture {
        let mut fixture = Fixture::new(false).unwrap();
        fixture.config.external_navigation = vec![".well-known/final.json".into()];
        let template = fixture
            .blobs
            .iter_mut()
            .find(|blob| blob.name == "page.html")
            .unwrap();
        template.bytes = markup.as_bytes().to_vec();
        template.artifact = ArtifactStorage::capture(
            template.artifact.id(),
            template.artifact.role(),
            template.artifact.media_type(),
            template.artifact.profile().clone(),
            &template.bytes,
        )
        .unwrap();
        fixture
    }
    let fixture = selected("<a href='/guide/.well-known/final.json'>Separate release metadata</a>");
    let rendered = fixture.render().unwrap();
    assert!(
        !rendered
            .products
            .iter()
            .any(|product| product.destination == ".well-known/final.json")
    );
    assert!(
        std::str::from_utf8(output(&rendered, "index.html"))
            .unwrap()
            .contains("/guide/.well-known/final.json")
    );
    for markup in [
        "<img src='/guide/.well-known/final.json'>",
        "<script src='/guide/.well-known/final.json'></script>",
        "<a download href='/guide/.well-known/final.json'>Download</a>",
        "<form action='/guide/.well-known/final.json'></form>",
    ] {
        assert_eq!(
            selected(markup).render().err().unwrap().code,
            "dependency_incomplete"
        );
    }
    let mut offline = fixture;
    offline.config.mode = site::Mode::Offline;
    assert_eq!(offline.render().err().unwrap().code, "site_config");
    for path in ["index.html", "assets/logo.svg", "../escape", "sitemap.xml"] {
        let mut collision = selected("<p>Public page</p>");
        collision.config.external_navigation = vec![path.into()];
        assert!(
            site::plan_outputs(
                &collision.config,
                &collision.resources(),
                &Limits::bounded()
            )
            .is_err()
        );
    }
}
