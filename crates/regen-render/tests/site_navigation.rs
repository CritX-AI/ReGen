// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "site")]
mod site_support;
use regen_core::{NeverCancel, contracts::Limits};
use regen_render::html::{self, NodeValue};
use site_support::Fixture;

#[test]
fn exact_dom_paths_select_real_hero_shared_logo_and_navigation_owners() {
    let fixture = Fixture::new(false).unwrap();
    let site = fixture.render().unwrap();
    let page = site
        .report
        .pages
        .iter()
        .find(|p| p.language == "de" && p.translation_id == "home")
        .unwrap();
    let product = site
        .products
        .iter()
        .find(|p| p.destination == page.destination)
        .unwrap();
    let native = html::parse(
        &product.bytes,
        product.artifact.id(),
        &html::ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    for target in &page.navigation {
        let mut node = native.tree();
        for index in &target.path {
            node = &node.children[*index];
        }
        assert!(matches!(&node.value,NodeValue::Element{local,..} if local==&target.tag));
        for id in target
            .content
            .iter()
            .chain(&target.text)
            .chain(&target.template)
        {
            assert_eq!(
                page.elements
                    .iter()
                    .filter(|element| &element.id == id)
                    .count(),
                1
            );
        }
        assert!(target.text.len() <= 1);
        assert!(target.text.iter().all(|id| target.content.contains(id)));
    }
    let owned = |tag: &str, owner: &str| {
        page.navigation
            .iter()
            .filter(|target| target.tag == tag)
            .any(|target| {
                target.content.iter().any(|id| {
                    page.elements.iter().any(|element| {
                        &element.id == id && element.origin.span.artifact_id == owner
                    })
                })
            })
    };
    assert!(
        owned("h1", "de-site"),
        "macro output must retain its actual localized hero contributor"
    );
    assert!(
        owned("img", "shared"),
        "explicit image alt contributor belongs to the shared source"
    );
    assert!(
        owned("a", "de-about"),
        "navigation title belongs to its target page, not the current page"
    );
    assert!(
        page.navigation
            .iter()
            .filter(|target| target.tag == "a")
            .any(|target| target.text.iter().any(|id| {
                page.elements.iter().any(|element| {
                    &element.id == id && element.origin.span.artifact_id == "de-about"
                })
            }))
    );
    assert!(
        page.navigation
            .iter()
            .filter(|target| target.tag == "img")
            .all(|target| target.text.is_empty()),
        "attribute alt contributors are not direct-text copy authority"
    );
    assert!(
        page.navigation
            .iter()
            .filter(|target| target.tag == "nav")
            .all(|target| target.content.iter().all(|id| page
                .elements
                .iter()
                .find(|element| &element.id == id)
                .unwrap()
                .origin
                .span
                .artifact_id
                != "de-about")),
        "child anchor content must not be promoted to its nav container"
    );
    assert_eq!(
        product.artifact.digest(),
        regen_core::sha256(&product.bytes)
    );
    let report_product = site
        .products
        .iter()
        .find(|p| p.destination == "regen-site.json")
        .unwrap();
    let serialized: serde_json::Value = serde_json::from_slice(&report_product.bytes).unwrap();
    assert!(serialized.get("pages").is_none());
    for entry in serialized["page_reports"].as_array().unwrap() {
        let product = site
            .products
            .iter()
            .find(|product| {
                Some(product.destination.as_str()) == entry["report"]["destination"].as_str()
            })
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&product.bytes).unwrap();
        assert!(body["page"]["navigation"].is_array());
    }
}

#[test]
fn precise_static_template_targets_keep_exact_original_prefixes_and_occurrences() {
    let fixture = Fixture::new(false).unwrap();
    let built = fixture.render().unwrap();
    for page in &built.report.pages {
        let product = built
            .products
            .iter()
            .find(|p| p.destination == page.destination)
            .unwrap();
        let ids: std::collections::BTreeSet<_> = page.elements.iter().map(|e| &e.id).collect();
        assert_eq!(ids.len(), page.elements.len());
        let targets: Vec<_> = page
            .navigation
            .iter()
            .filter(|target| !target.template.is_empty())
            .collect();
        assert!(
            !targets.is_empty(),
            "static template targets cannot all degrade to unavailable"
        );
        for target in targets {
            for id in &target.template {
                let element = page.elements.iter().find(|e| &e.id == id).unwrap();
                let source = fixture
                    .blobs
                    .iter()
                    .find(|b| b.artifact.id() == element.origin.span.artifact_id)
                    .unwrap();
                assert_eq!(
                    &source.bytes[element.origin.span.start..element.origin.span.end],
                    &product.bytes[element.output_start..element.output_end]
                );
                assert!(
                    source.bytes[element.origin.span.start..element.origin.span.end]
                        .starts_with(format!("<{}", target.tag).as_bytes())
                );
                assert_eq!(element.origin.basis, "native_template");
                assert_eq!(element.origin.pointer, None);
            }
        }
    }
}

#[test]
fn textless_graphic_has_no_borrowed_surrounding_label_content() {
    let mut fixture = Fixture::new(false).unwrap();
    let blob = fixture
        .blobs
        .iter_mut()
        .find(|b| b.name == "nav.html")
        .unwrap();
    blob.bytes=br#"<nav><a href="{{ current_path }}"><img src="{{ assets['logo.svg'] }}">{{ site.nav_label }}</a></nav>"#.to_vec();
    blob.artifact = regen_core::ArtifactStorage::capture(
        blob.artifact.id(),
        blob.artifact.role(),
        blob.artifact.media_type(),
        blob.artifact.profile().clone(),
        &blob.bytes,
    )
    .unwrap();
    let built = fixture.render().unwrap();
    for page in &built.report.pages {
        assert!(
            page.navigation
                .iter()
                .filter(|target| target.tag == "img")
                .all(|target| target.content.is_empty())
        );
        assert!(
            page.navigation
                .iter()
                .filter(|target| target.tag == "a")
                .any(|target| !target.content.is_empty())
        );
    }
}

#[test]
fn report_dom_digest_binds_the_same_explicit_browser_node_shape() {
    let mut fixture = Fixture::new(false).unwrap();
    let blob = fixture
        .blobs
        .iter_mut()
        .find(|b| b.name == "page.html")
        .unwrap();
    blob.bytes = "<!doctype html><html><head></head><body><h1>Grüße 🌍</h1></body></html>"
        .as_bytes()
        .to_vec();
    blob.artifact = regen_core::ArtifactStorage::capture(
        blob.artifact.id(),
        blob.artifact.role(),
        blob.artifact.media_type(),
        blob.artifact.profile().clone(),
        &blob.bytes,
    )
    .unwrap();
    let built = fixture.render().unwrap();
    let ns = "http://www.w3.org/1999/xhtml";
    for page in &built.report.pages {
        let product = built
            .products
            .iter()
            .find(|product| product.destination == page.destination)
            .unwrap();
        let text = std::str::from_utf8(&product.bytes).unwrap();
        let marker = text
            .rsplit_once("<!--")
            .unwrap()
            .1
            .strip_suffix("-->")
            .unwrap();
        assert!(marker.starts_with("regen-source-binding/1 "));
        let shape = serde_json::json!([
            "document",
            [
                ["doctype", "html", "", ""],
                [
                    "element",
                    ns,
                    "html",
                    [],
                    [
                        ["element", ns, "head", [], [], null],
                        [
                            "element",
                            ns,
                            "body",
                            [],
                            [["element", ns, "h1", [], [["text", "Grüße 🌍"]], null]],
                            null
                        ]
                    ],
                    null
                ],
                ["comment", marker]
            ]
        ]);
        let expected = regen_core::sha256(&serde_json::to_vec(&shape).unwrap());
        assert_eq!(page.dom_sha256, expected);
    }
}

#[test]
fn loaded_generation_changes_when_exact_source_bytes_change_even_if_html_text_does_not() {
    let mut fixture = Fixture::new(false).unwrap();
    let before = fixture.render().unwrap();
    let blob = fixture
        .blobs
        .iter_mut()
        .find(|blob| blob.name == "de-home")
        .unwrap();
    blob.bytes.extend_from_slice(b" ");
    blob.artifact = regen_core::ArtifactStorage::capture(
        blob.artifact.id(),
        blob.artifact.role(),
        blob.artifact.media_type(),
        blob.artifact.profile().clone(),
        &blob.bytes,
    )
    .unwrap();
    let after = fixture.render().unwrap();
    let original = before
        .products
        .iter()
        .find(|product| product.destination == "index.html")
        .unwrap();
    let changed = after
        .products
        .iter()
        .find(|product| product.destination == "index.html")
        .unwrap();
    fn strip(bytes: &[u8]) -> &str {
        std::str::from_utf8(bytes)
            .unwrap()
            .rsplit_once("<!--regen-source-binding/1 ")
            .unwrap()
            .0
    }
    assert_eq!(strip(&original.bytes), strip(&changed.bytes));
    assert_ne!(original.artifact.digest(), changed.artifact.digest());
    assert_ne!(
        before.report.pages[0].dom_sha256,
        after.report.pages[0].dom_sha256
    );
}

#[test]
fn an_adapter_root_selector_cannot_turn_a_whole_source_into_a_field_location() {
    let mut fixture = Fixture::new(false).unwrap();
    let bytes = fixture
        .blobs
        .iter()
        .find(|blob| blob.name == "de-home")
        .unwrap()
        .bytes
        .clone();
    let end = bytes.len();
    fixture
        .add(
            "root-original.json",
            "root-original",
            regen_render::site::ResourceKind::Original,
            "site-original",
            (
                "application/json",
                site_support::binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES)
                    .unwrap(),
            ),
            bytes,
        )
        .unwrap();
    fixture
        .config
        .adapted_origins
        .push(regen_render::site::AdaptedOrigin {
            data: "de-home".into(),
            pointer: "/title".into(),
            source: "root-original.json".into(),
            source_pointer: Some(String::new()),
            start: 0,
            end,
            adapter: site_support::binding(
                "explicit-root-projection",
                b"declared root is not a content field",
            )
            .unwrap(),
        });
    let built = fixture.render().unwrap();
    assert!(
        built
            .report
            .pages
            .iter()
            .flat_map(|page| &page.elements)
            .all(|element| element.origin.span.artifact_id != "root-original")
    );
}

#[test]
fn multiple_direct_text_emits_do_not_establish_a_single_copy_occurrence() {
    let mut fixture = Fixture::new(false).unwrap();
    let blob = fixture
        .blobs
        .iter_mut()
        .find(|blob| blob.name == "nav.html")
        .unwrap();
    blob.bytes =
        br#"<nav><a href="{{ current_path }}">{{ site.nav_label }}{{ site.hero }}</a></nav>"#
            .to_vec();
    blob.artifact = regen_core::ArtifactStorage::capture(
        blob.artifact.id(),
        blob.artifact.role(),
        blob.artifact.media_type(),
        blob.artifact.profile().clone(),
        &blob.bytes,
    )
    .unwrap();
    let built = fixture.render().unwrap();
    for page in &built.report.pages {
        assert!(
            page.navigation
                .iter()
                .filter(|target| target.tag == "a")
                .any(|target| target.content.len() > 1 && target.text.is_empty())
        );
    }
}

#[test]
fn static_literal_labels_stay_template_only_not_ctrl_content() {
    let mut fixture = Fixture::new(false).unwrap();
    let blob = fixture
        .blobs
        .iter_mut()
        .find(|blob| blob.name == "nav.html")
        .unwrap();
    blob.bytes = br#"<nav><a href="{{ current_path }}">Literal label</a></nav>"#.to_vec();
    blob.artifact = regen_core::ArtifactStorage::capture(
        blob.artifact.id(),
        blob.artifact.role(),
        blob.artifact.media_type(),
        blob.artifact.profile().clone(),
        &blob.bytes,
    )
    .unwrap();
    let built = fixture.render().unwrap();
    for page in &built.report.pages {
        let nav = page
            .navigation
            .iter()
            .find(|target| target.tag == "nav")
            .unwrap();
        let anchor = page
            .navigation
            .iter()
            .find(|target| {
                target.tag == "a"
                    && target.path.starts_with(&nav.path)
                    && target.path.len() == nav.path.len() + 1
            })
            .unwrap();
        assert!(anchor.content.is_empty());
        assert!(anchor.text.is_empty());
        assert!(!anchor.template.is_empty());
    }
}

#[test]
fn repeated_macro_navigation_fits_selected_report_budget_without_losing_trace()
-> regen_core::Result<()> {
    let mut fixture = Fixture::new(false).unwrap();
    let blob = fixture
        .blobs
        .iter_mut()
        .find(|blob| blob.name == "page.html")
        .unwrap();
    blob.bytes = br#"{% extends "base.html" %}{% import "hero.html" as hero %}{% block body %}{% for n in range(end=40) %}{{ hero::hero(value=site.hero) }}{% endfor %}{% endblock body %}"#.to_vec();
    blob.artifact = regen_core::ArtifactStorage::capture(
        blob.artifact.id(),
        blob.artifact.role(),
        blob.artifact.media_type(),
        blob.artifact.profile().clone(),
        &blob.bytes,
    )
    .unwrap();
    let config = site_support::bytes(&fixture.config).unwrap();
    let artifact = regen_core::ArtifactStorage::capture(
        "site-config",
        "configuration",
        "application/json",
        site_support::binding(
            regen_render::site::CONFIG_ID,
            regen_render::site::CONFIG_SCHEMA,
        )
        .unwrap(),
        &config,
    )
    .unwrap();
    let mut limits = Limits::bounded();
    limits.report_bytes = 2 * 1024 * 1024;
    let built = regen_render::site::inspect(
        regen_render::site::Resource {
            name: "site.json",
            kind: regen_render::site::ResourceKind::Data,
            artifact: &artifact,
            bytes: &config,
        },
        &fixture.resources(),
        &regen_render::site::Generation::full(&limits),
        &NeverCancel,
    )?;
    for page in &built.report.pages {
        let targets: Vec<_> = page
            .navigation
            .iter()
            .filter(|target| target.tag == "h1")
            .collect();
        assert_eq!(targets.len(), 40);
        let expected = format!("{}-site", page.language);
        for target in targets {
            let source = page
                .elements
                .iter()
                .find(|element| &element.id == target.content.first().unwrap())
                .unwrap();
            assert_eq!(source.origin.span.artifact_id, expected);
            assert_eq!(source.origin.pointer.as_deref(), Some("/hero"));
            for id in &target.content {
                let contributor = page
                    .elements
                    .iter()
                    .find(|element| &element.id == id)
                    .unwrap();
                assert_eq!(
                    contributor.origin.span.artifact_id,
                    source.origin.span.artifact_id
                );
                assert_eq!(contributor.origin.span.start, source.origin.span.start);
                assert_eq!(contributor.origin.span.end, source.origin.span.end);
                assert!(
                    contributor
                        .counterparts
                        .iter()
                        .all(|counterpart| counterpart.available
                            && counterpart.origins[0].pointer.as_deref() == Some("/hero"))
                );
            }
            assert!(!target.template.is_empty());
        }
        assert_eq!(page.rendering.observations.iter().filter(|event|
            matches!(event, regen_render::template::Observation::Frame {kind,..} if kind == "macro")
        ).count(), 40, "navigation compaction must not remove the native execution trace");
    }
    assert!(
        built
            .products
            .iter()
            .find(|product| product.destination == "regen-site.json")
            .unwrap()
            .bytes
            .len() as u64
            <= limits.report_bytes
    );
    Ok(())
}

#[test]
fn conditional_dependencies_do_not_replace_distinct_equal_text_origins() {
    let mut fixture = Fixture::new(false).unwrap();
    for blob in &mut fixture.blobs {
        let bytes=match blob.name.as_str() {
            "de-home"=>Some(br#"{"title":"Start","description":"Description","optional":"","dupe_a":"Same","dupe_b":"Same"}"#.as_slice()),
            "en-home"=>Some(br#"{"title":"Home","description":"Description","optional":"","dupe_a":"First","dupe_b":"Second"}"#.as_slice()),
            "page.html"=>Some(br#"{% extends "base.html" %}{% block body %}{% if page.dupe_a is defined %}<b>{{ page.dupe_a }}</b><b>{{ page.dupe_b }}</b><i>Static</i>{% endif %}{% endblock body %}"#.as_slice()),
            _=>None,
        };
        if let Some(bytes) = bytes {
            blob.bytes = bytes.to_vec();
            blob.artifact = regen_core::ArtifactStorage::capture(
                blob.artifact.id(),
                blob.artifact.role(),
                blob.artifact.media_type(),
                blob.artifact.profile().clone(),
                bytes,
            )
            .unwrap();
        }
    }
    let built = fixture.render().unwrap();
    for page in built
        .report
        .pages
        .iter()
        .filter(|page| page.translation_id == "home")
    {
        let targets = page
            .navigation
            .iter()
            .filter(|target| target.tag == "b")
            .collect::<Vec<_>>();
        assert_eq!(targets.len(), 2);
        for (target, pointer) in targets.iter().zip(["/dupe_a", "/dupe_b"]) {
            assert_eq!(target.content.len(), 1);
            assert_eq!(target.text, target.content);
            let element = page
                .elements
                .iter()
                .find(|element| element.id == target.content[0])
                .unwrap();
            assert_eq!(element.origin.pointer.as_deref(), Some(pointer));
            assert!(
                element
                    .counterparts
                    .iter()
                    .all(|counterpart| counterpart.available
                        && counterpart.origins.len() == 1
                        && counterpart.origins[0].pointer.as_deref() == Some(pointer))
            );
        }
        let literal = page
            .navigation
            .iter()
            .find(|target| target.tag == "i")
            .unwrap();
        assert!(literal.content.is_empty());
        assert!(
            page.rendering.observations.iter().any(|event| match event {
                regen_render::template::Observation::Lookup {
                    consumer: Some(index),
                    ..
                } => matches!(
                    page.rendering.observations[*index],
                    regen_render::template::Observation::Enter { kind: "if", .. }
                ),
                _ => false,
            }),
            "control lookup remains in the complete native trace"
        );
    }
}
