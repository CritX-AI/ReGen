// SPDX-License-Identifier: Apache-2.0
//! Pages written in any declared media type and site data in every structured
//! format ReGen reads.
#![cfg(all(feature = "site", feature = "toml", feature = "yaml"))]
mod site_support;
use regen_render::site::{self, ResourceKind};
use site_support::{Fixture, binding};

fn output<'a>(site: &'a site::Inspection, path: &str) -> &'a site::Product {
    site.products
        .iter()
        .find(|p| p.destination == path)
        .unwrap_or_else(|| panic!("no product {path}"))
}
fn refused(result: regen_core::Result<site::Inspection>) -> regen_core::Error {
    match result {
        Ok(_) => panic!("the build was admitted"),
        Err(error) => error,
    }
}
#[test]
fn selected_evidence_is_detached_from_identical_delivered_bytes() -> regen_core::Result<()> {
    let fixture = Fixture::new(true)?;
    let config = site_support::bytes(&fixture.config)?;
    let artifact = regen_core::ArtifactStorage::capture(
        "config",
        "configuration",
        "application/json",
        binding(site::CONFIG_ID, site::CONFIG_SCHEMA)?,
        &config,
    )?;
    let render = |complete| {
        site::render_with(
            site::Resource {
                name: "site.json",
                kind: ResourceKind::Data,
                artifact: &artifact,
                bytes: &config,
            },
            &fixture.resources(),
            &site::Generation::site(&regen_core::contracts::Limits::bounded(), complete),
            &regen_core::NeverCancel,
        )
    };
    let plain = render(false)?;
    let observed = render(true)?;
    assert!(plain.members.is_empty());
    let members: Vec<_> = observed
        .members
        .iter()
        .map(|p| p.destination.as_str())
        .collect();
    assert!(members.contains(&"regen-site.json") && members.contains(&"offline-packet.json"));
    assert_eq!(
        members
            .iter()
            .filter(|p| p.starts_with("regen-site-pages/"))
            .count(),
        4
    );
    assert_eq!(plain.products.len(), 6);
    assert_eq!(plain.products.len(), observed.products.len());
    for (a, b) in plain.products.iter().zip(&observed.products) {
        assert_eq!((&a.destination, &a.bytes), (&b.destination, &b.bytes));
        assert!(!members.contains(&a.destination.as_str()));
        assert!(
            !a.bytes
                .windows(b"regen-source-binding/1".len())
                .any(|w| w == b"regen-source-binding/1")
        );
    }
    Ok(())
}
fn tera() -> (&'static str, regen_core::BindingStorage) {
    (
        "text/x-tera",
        binding("tera-pinned-renderer", regen_core::PROFILES_BYTES).unwrap(),
    )
}
/// The fixture with one more page per language, written as `file` from `template`.
fn with_text_page(file: &str, media_type: Option<&str>, template: &[u8]) -> Fixture {
    let mut fixture = Fixture::new(true).unwrap();
    for language in ["de", "en"] {
        fixture.config.pages.push(serde_json::from_value(serde_json::json!({"translation_id":"agents","language":language,
            "slug":if language == "de" {""} else {"agents"},"file":file,"media_type":media_type,"template":"agents.tera","data":format!("{language}-agents")})).unwrap());
        let json = binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES).unwrap();
        fixture
            .add(
                &format!("{language}-agents"),
                &format!("{language}-agents"),
                ResourceKind::Data,
                "source",
                ("application/json", json),
                format!(
                    r#"{{"title":"Agents {language}","description":"","raw":"<b>&amp; \"q\""}}"#
                )
                .into_bytes(),
            )
            .unwrap();
    }
    fixture
        .add(
            "agents.tera",
            "agents-template",
            ResourceKind::Template,
            "template",
            tera(),
            template.to_vec(),
        )
        .unwrap();
    fixture
}
#[test]
fn a_text_page_is_written_byte_exact_with_its_media_type_and_no_html_processing() {
    let template = b"# {{ page.title }}\n{% for item in navigation %}- {{ item.title }} ({{ item.media_type }}) {{ item.path }}\n{% endfor %}{{ page.raw }}\n";
    let fixture = with_text_page("agents.txt", None, template);
    let first = fixture.render().unwrap();
    let second = fixture.render().unwrap();
    assert_eq!(
        first
            .products
            .iter()
            .map(|p| (&p.destination, &p.bytes))
            .collect::<Vec<_>>(),
        second
            .products
            .iter()
            .map(|p| (&p.destination, &p.bytes))
            .collect::<Vec<_>>()
    );
    // The default language writes it at the root, the other below its slug.
    let text = output(&first, "agents.txt");
    assert_eq!(text.artifact.media_type(), "text/plain");
    assert_eq!(
        text.artifact.profile().id(),
        "asset-inventory-and-opaque-copy"
    );
    assert_eq!(
        std::str::from_utf8(&text.bytes).unwrap(),
        "# Agents de\n- Start (text/html) index.html\n- Ueber uns (text/html) ueber-uns/index.html\n- Agents de (text/plain) agents.txt\n<b>&amp; \"q\"\n"
    );
    assert_eq!(
        output(&first, "en/agents/agents.txt").artifact.media_type(),
        "text/plain"
    );
    // HTML pages stay HTML, and still link the text page as an ordinary route.
    let home = output(&first, "index.html");
    assert_eq!(home.artifact.media_type(), "text/html");
    let route = first
        .report
        .routes
        .iter()
        .find(|r| r.destination == "agents.txt")
        .unwrap();
    assert_eq!(
        (route.route.as_str(), route.media_type.as_str()),
        ("/agents.txt", "text/plain")
    );
    assert_eq!(route.canonical, "https://example.org/guide/agents.txt");
    // The sitemap lists the HTML pages only; the inventory records every payload.
    let sitemap = std::str::from_utf8(&output(&first, "sitemap.xml").bytes)
        .unwrap()
        .to_owned();
    assert!(!sitemap.contains("agents.txt") && sitemap.contains("https://example.org/guide/en/"));
    let alternates = concat!(
        "<xhtml:link rel=\"alternate\" hreflang=\"de\" href=\"https://example.org/guide/ueber-uns/\"/>",
        "<xhtml:link rel=\"alternate\" hreflang=\"en\" href=\"https://example.org/guide/en/about/\"/>",
    );
    for location in ["ueber-uns/", "en/about/"] {
        assert!(sitemap.contains(&format!(
            "<loc>https://example.org/guide/{location}</loc>{alternates}</url>"
        )));
    }
    assert!(
        first
            .report
            .payloads
            .iter()
            .any(|p| p.destination == "agents.txt" && p.artifact.media_type() == "text/plain")
    );
    // The page has a report; without a DOM it binds the digest of its bytes.
    let record = first
        .report
        .pages
        .iter()
        .find(|p| p.destination == "agents.txt")
        .unwrap();
    assert_eq!(record.dom_sha256, regen_core::sha256(&text.bytes));
    assert!(record.navigation.is_empty());
    // The plan declares exactly what was written.
    let planned = site::plan_outputs(
        &fixture.config,
        &fixture.resources(),
        &regen_core::contracts::Limits::bounded(),
    )
    .unwrap();
    let declared = planned
        .iter()
        .find(|o| o.destination == "agents.txt")
        .unwrap();
    assert_eq!(
        (declared.media_type.as_str(), declared.profile.id()),
        ("text/plain", "asset-inventory-and-opaque-copy")
    );
    assert_eq!(
        site::page_output_media(&fixture.config).unwrap(),
        ["text/plain"]
    );
}
#[test]
fn declared_media_types_json_checks_and_unknown_extensions() {
    // An explicit media type for any extension; JSON must be JSON.
    let csv = with_text_page(
        "agents.data",
        Some("text/csv"),
        b"id,title\n{{ translation_id }},{{ page.title }}\n",
    )
    .render()
    .unwrap();
    assert_eq!(
        output(&csv, "agents.data").artifact.media_type(),
        "text/csv"
    );
    assert_eq!(
        output(&csv, "agents.data").bytes,
        b"id,title\nagents,Agents de\n"
    );
    let json = with_text_page(
        "agents.json",
        None,
        br#"{"title":{{ page.title | json_encode() }}}"#,
    )
    .render()
    .unwrap();
    assert_eq!(
        output(&json, "agents.json").artifact.profile().id(),
        "json-rfc8259-unique-utf8"
    );
    let broken =
        refused(with_text_page("agents.json", None, br#"{"title":"a","title":"b"}"#).render());
    assert!(
        broken
            .message
            .contains("is application/json, but its rendering is not unique-key JSON"),
        "{}",
        broken.message
    );
    let unknown = refused(with_text_page("agents.zzz", None, b"x").render());
    assert!(
        unknown
            .message
            .contains("has no known media type; declare \"media_type\""),
        "{}",
        unknown.message
    );
    let unsafe_name = refused(with_text_page("../x.txt", None, b"x").render());
    assert!(
        unsafe_name.message.contains("must be one plain file name"),
        "{}",
        unsafe_name.message
    );
    // A text page in the root never collides with a generated record.
    let collision = refused(with_text_page("sitemap.xml", None, b"<x/>").render());
    assert_eq!(collision.code, "site_config");
    // An XML page autoescapes nothing: the template escapes with escape_xml.
    let xml = with_text_page("agents.xml", None, b"<t>{{ page.raw | escape_xml }}</t>")
        .render()
        .unwrap();
    assert_eq!(
        output(&xml, "agents.xml").bytes,
        b"<t>&lt;b&gt;&amp;amp; &quot;q&quot;</t>"
    );
}
const TOML: &[u8] = b"title = \"Start (TOML)\"\ndescription = \"\"\noptional = \"from <toml>\"\n\n[[rules]]\nid = \"R1\"\n";
const YAML: &[u8] = b"nav_label: Pages\nhero: Welcome from YAML\n";
fn with_formats() -> Fixture {
    let mut fixture = Fixture::new(false).unwrap();
    fixture
        .config
        .pages
        .iter_mut()
        .find(|p| p.data == "de-home")
        .unwrap()
        .data = "de-home.toml".into();
    fixture
        .config
        .languages
        .iter_mut()
        .find(|l| l.code == "en")
        .unwrap()
        .data = "en-site.data".into();
    fixture
        .config
        .data_formats
        .insert("en-site.data".into(), "yaml".into());
    fixture
        .add(
            "de-home.toml",
            "de-home-toml",
            ResourceKind::Data,
            "source",
            (
                "application/toml",
                binding("toml11", regen_core::PROFILES_BYTES).unwrap(),
            ),
            TOML.to_vec(),
        )
        .unwrap();
    fixture
        .add(
            "en-site.data",
            "en-site-yaml",
            ResourceKind::Data,
            "source",
            (
                "application/yaml",
                binding("yaml12-core-single-string-keys", regen_core::PROFILES_BYTES).unwrap(),
            ),
            YAML.to_vec(),
        )
        .unwrap();
    fixture
}
#[test]
fn toml_and_yaml_data_are_read_by_regen_readers_with_spans_in_their_originals() {
    let fixture = with_formats();
    let first = fixture.render().unwrap();
    assert_eq!(
        first.products.iter().map(|p| &p.bytes).collect::<Vec<_>>(),
        fixture
            .render()
            .unwrap()
            .products
            .iter()
            .map(|p| &p.bytes)
            .collect::<Vec<_>>()
    );
    let home = std::str::from_utf8(&output(&first, "index.html").bytes).unwrap();
    assert!(
        home.contains("<h2>Start (TOML)</h2>") && home.contains("<aside>from &lt;toml&gt;</aside>"),
        "{home}"
    );
    assert!(
        std::str::from_utf8(&output(&first, "en/index.html").bytes)
            .unwrap()
            .contains("<h1>Welcome from YAML</h1>")
    );
    // Resources are recorded by the digest of their original bytes.
    let toml = first
        .report
        .resources
        .iter()
        .find(|r| r.logical_name == "de-home.toml")
        .unwrap();
    assert_eq!(
        (toml.artifact.digest(), toml.artifact.media_type()),
        (regen_core::sha256(TOML).as_str(), "application/toml")
    );
    // A value's origin is its span in the TOML file, never an offset in the converted JSON.
    let page = first
        .report
        .pages
        .iter()
        .find(|p| p.destination == "index.html")
        .unwrap();
    let origin = &page.origins["/page/optional"];
    assert_eq!(
        (
            origin.basis,
            origin.span.artifact_id.as_str(),
            origin.profile.id()
        ),
        ("native_converted", "de-home-toml", "toml11")
    );
    assert_eq!(
        &TOML[origin.span.start..origin.span.end],
        b"\"from <toml>\""
    );
    assert_eq!(origin.pointer.as_deref(), Some("/optional"));
    let yaml = &first
        .report
        .pages
        .iter()
        .find(|p| p.destination == "en/index.html")
        .unwrap()
        .origins["/site/hero"];
    assert_eq!(&YAML[yaml.span.start..yaml.span.end], b"Welcome from YAML");
}
#[test]
fn data_formats_are_checked_against_the_supplied_bytes() {
    let mut fixture = with_formats();
    fixture
        .config
        .data_formats
        .insert("en-site.data".into(), "toml".into());
    let mismatch = refused(fixture.render());
    assert!(
        mismatch
            .message
            .contains("is declared toml in data_formats but supplied as yaml"),
        "{}",
        mismatch.message
    );
    let mut fixture = with_formats();
    fixture
        .config
        .data_formats
        .insert("absent.json".into(), "json".into());
    assert!(
        refused(fixture.render())
            .message
            .contains("not a selected data resource")
    );
    let mut fixture = with_formats();
    fixture
        .blobs
        .iter_mut()
        .find(|b| b.name == "de-home.toml")
        .unwrap()
        .bytes = b"title = \"x\"\ntitle = \"y\"\n".to_vec();
    let artifact = &mut fixture
        .blobs
        .iter_mut()
        .find(|b| b.name == "de-home.toml")
        .unwrap();
    artifact.artifact = regen_core::ArtifactStorage::capture(
        "de-home-toml",
        "source",
        "application/toml",
        binding("toml11", regen_core::PROFILES_BYTES).unwrap(),
        &artifact.bytes,
    )
    .unwrap();
    let duplicate = refused(fixture.render());
    assert!(
        duplicate.message.contains("de-home.toml (toml)"),
        "{}",
        duplicate.message
    );
}
