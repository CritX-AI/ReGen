// SPDX-License-Identifier: Apache-2.0
#![allow(dead_code)]
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, Error, NeverCancel, Result, contracts::Limits,
    sha256,
};
use regen_formats::json::Document;
use regen_render::{
    provider,
    site::{self, Config, Resource, ResourceKind},
};
use serde_json::{Value, json};

pub struct Blob {
    pub name: String,
    pub kind: ResourceKind,
    pub artifact: ArtifactStorage,
    pub bytes: Vec<u8>,
}
pub struct Fixture {
    pub config: Config,
    pub blobs: Vec<Blob>,
}
pub fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", sha256(bytes))
}
pub fn bytes(value: &impl serde::Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|e| Error::invalid("fixture_json", e.to_string()))
}
impl Fixture {
    pub fn new(offline: bool) -> Result<Self> {
        let config:Config=serde_json::from_value(json!({"format":"regen.site-config/1","site_id":"generic-field-guide",
            "site":{"title":"Field guide","base_url":"https://example.org/guide/","default_language":"de"},
            "languages":[{"code":"de","name":"Deutsch","direction":"ltr","data":"de-site"},{"code":"en","name":"English","direction":"ltr","data":"en-site"}],
            "pages":[{"translation_id":"home","language":"de","slug":"","template":"page.html","data":"de-home"},
                {"translation_id":"about","language":"de","slug":"ueber-uns","template":"page.html","data":"de-about"},
                {"translation_id":"home","language":"en","slug":"","template":"page.html","data":"en-home"},
                {"translation_id":"about","language":"en","slug":"about","template":"page.html","data":"en-about"}],
            "shared":"shared","assets":[{"resource":"logo.svg","destination":"assets/logo.svg"}],
            "mode":if offline{"offline"}else{"deployed"},"adapted_origins":[]})).map_err(|e|Error::invalid("fixture",e.to_string()))?;
        let mut fixture = Self {
            config,
            blobs: Vec::new(),
        };
        let json = binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES)?;
        for (id, data) in [
            (
                "de-site",
                b"{\r\n  \"nav_label\": \"Seiten\",\r\n  \"hero\": \"Gr\xc3\xbc\xc3\x9fe\"\r\n}"
                    .as_slice(),
            ),
            ("en-site", br#"{"nav_label":"Pages","hero":"Welcome"}"#),
            (
                "de-home",
                br#"{"title":"Start","description":"","optional":""}"#,
            ),
            (
                "en-home",
                br#"{"title":"Home","description":"","optional":"Only English"}"#,
            ),
            ("de-about", br#"{"title":"Ueber uns","description":""}"#),
            ("en-about", br#"{"title":"About","description":""}"#),
            (
                "shared",
                br#"{"logo_name":"Open field guide","nav_suffix":" / ","empty":""}"#,
            ),
        ] {
            fixture.add(
                id,
                id,
                ResourceKind::Data,
                "source",
                ("application/json", json.clone()),
                data.to_vec(),
            )?;
        }
        let tera = binding("tera-pinned-renderer", regen_core::PROFILES_BYTES)?;
        for (name,id,data) in [
            ("base.html","base-template",br#"<!doctype html><html lang="{{ language.code }}" dir="{{ language.direction }}"><head><meta charset="utf-8"><title>{{ page.title }} - {{ project.title }}</title><link rel="canonical" href="{{ canonical_url }}">{% for alternate in alternates %}<link rel="alternate" hreflang="{{ alternate.code }}" href="{{ alternate.url }}">{% endfor %}</head><body>{% include "nav.html" %}{% for alternate in alternates %}<a href="{{ alternate.path }}">{{ alternate.name }}</a>{% endfor %}{% block body %}{% endblock body %}</body></html>"#.as_slice()),
            ("nav.html","shared-navigation",br#"<nav><img src="{{ assets['logo.svg'] }}" alt="{{ shared.logo_name }}"><strong>{{ site.nav_label }}</strong>{{ shared.nav_suffix }}{% for item in navigation %}<a href="{{ item.path }}">{{ item.title }}</a>{% endfor %}</nav>"#),
            ("hero.html","shared-hero",br#"{% macro hero(value) %}<h1>{{ value }}</h1>{% endmacro hero %}"#),
            ("page.html","page-template",br#"{% extends "base.html" %}{% import "hero.html" as hero %}{% block body %}{{ hero::hero(value=site.hero) }}<main><h2>{{ page.title }}</h2><p>{{ page.description }}</p>{% if page.optional is defined and page.optional %}<aside>{{ page.optional }}</aside>{% endif %}<span>{{ shared.empty }}</span></main>{% endblock body %}"#)] {
            fixture.add(name,id,ResourceKind::Template,"template",("text/x-tera",tera.clone()),data.to_vec())?;
        }
        fixture.add("logo.svg","logo",ResourceKind::Asset,"site-asset",("image/svg+xml",binding("asset-inventory-and-opaque-copy",regen_core::PROFILES_BYTES)?),br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="3"/></svg>"#.to_vec())?;
        Ok(fixture)
    }
    pub fn add(
        &mut self,
        name: &str,
        id: &str,
        kind: ResourceKind,
        role: &str,
        (media, profile): (&str, BindingStorage),
        bytes: Vec<u8>,
    ) -> Result<Value> {
        let artifact = ArtifactStorage::capture(id, role, media, profile, &bytes)?;
        let value = serde_json::to_value(&artifact)
            .map_err(|e| Error::invalid("fixture", e.to_string()))?;
        self.blobs.push(Blob {
            name: name.into(),
            kind,
            artifact,
            bytes,
        });
        Ok(value)
    }
    pub fn resources(&self) -> Vec<Resource<'_>> {
        self.blobs
            .iter()
            .map(|b| Resource {
                name: &b.name,
                kind: b.kind,
                artifact: &b.artifact,
                bytes: &b.bytes,
            })
            .collect()
    }
    pub fn render(&self) -> Result<site::Inspection> {
        let bytes = bytes(&self.config)?;
        let artifact = ArtifactStorage::capture(
            "site-config",
            "configuration",
            "application/json",
            binding(site::CONFIG_ID, site::CONFIG_SCHEMA)?,
            &bytes,
        )?;
        site::inspect(
            Resource {
                name: "site.json",
                kind: ResourceKind::Data,
                artifact: &artifact,
                bytes: &bytes,
            },
            &self.resources(),
            &site::Generation::full(&Limits::bounded()),
            &NeverCancel,
        )
    }
}
pub struct Prepared {
    pub fixture: Fixture,
    pub plan: Vec<u8>,
    pub policy: Vec<u8>,
    pub destinations: Vec<(String, String)>,
}
fn resource(name: &str, artifact: Value, kind: &str) -> Value {
    json!({"logical_id":name,"artifact":artifact,"kind":kind,"base":null})
}
fn operation(
    implementation: &Value,
    op: &str,
    profile: &BindingStorage,
    artifact: &Value,
    schema: &BindingStorage,
) -> Value {
    json!({"implementation":implementation,"operation":op,"profile":profile,"config":{"artifact":artifact,"schema":schema}})
}
/// A real ordinary BuildPlan; no custom scheduler or install protocol.
pub fn prepare(mut fixture: Fixture, implementation: &Value) -> Result<Prepared> {
    let limits = Limits::bounded();
    let common = binding(
        "urn:regen:contract:common:1",
        regen_core::COMMON_SCHEMA_BYTES,
    )?;
    let config_binding = binding(site::CONFIG_ID, site::CONFIG_SCHEMA)?;
    let render_config = binding("urn:regen:render:config:1", provider::CONFIG_SCHEMA)?;
    let json = binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES)?;
    let html = binding("html-pinned-tree-construction", regen_core::PROFILES_BYTES)?;
    let opaque = binding(
        "asset-inventory-and-opaque-copy",
        regen_core::PROFILES_BYTES,
    )?;
    let mut resources = Vec::new();
    let mut inputs = Vec::new();
    let mut ports = Vec::new();
    for blob in &fixture.blobs {
        let artifact = serde_json::to_value(&blob.artifact)
            .map_err(|e| Error::invalid("fixture", e.to_string()))?;
        match blob.kind {
            ResourceKind::Data => {
                ports.push(json!({"role":blob.artifact.role(),"artifact_id":blob.artifact.id()}));
                inputs.push(artifact);
            }
            ResourceKind::Template => resources.push(resource(
                &blob.name,
                artifact,
                if blob.name == "nav.html" {
                    "include"
                } else if blob.name == "hero.html" {
                    "import"
                } else {
                    "template"
                },
            )),
            _ => resources.push(resource(&blob.name, artifact, "data")),
        }
    }
    let outputs = site::plan_outputs_with(
        &fixture.config,
        &fixture.resources(),
        &site::Generation::full(&limits),
    )?;
    let evidence = fixture.add(
        "evidence.json",
        "fixture-site-evidence",
        ResourceKind::Data,
        "site-evidence",
        ("application/json", json.clone()),
        br#""complete""#.to_vec(),
    )?;
    resources.push(resource("evidence.json", evidence, "data"));
    for (index, (id, schema)) in [
        (
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        ),
        (site::CONFIG_ID, site::CONFIG_SCHEMA),
        (site::RESULT_ID, site::RESULT_SCHEMA),
        (
            "urn:regen:site:static-inventory:1",
            site::STATIC_INVENTORY_SCHEMA,
        ),
        ("urn:regen:render:config:1", provider::CONFIG_SCHEMA),
        ("urn:regen:render:results:1", provider::RESULT_SCHEMA),
        ("regen.profiles/1", regen_core::PROFILES_BYTES),
    ]
    .iter()
    .enumerate()
    {
        let name = format!("schema-{index}");
        let artifact = fixture.add(
            &name,
            &name,
            ResourceKind::Data,
            "schema",
            ("application/json", binding(id, schema)?),
            schema.to_vec(),
        )?;
        resources.push(resource(&format!("{name}.json"), artifact, "schema"));
    }
    let config = fixture.add(
        "site-config",
        "site-config",
        ResourceKind::Data,
        "configuration",
        ("application/json", config_binding.clone()),
        bytes(&fixture.config)?,
    )?;
    let mut parsers = Vec::new();
    for (index, profile) in [&json, &html, &opaque].iter().enumerate() {
        let name = format!("parse-{index}");
        let parse = json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"});
        let artifact = fixture.add(
            &name,
            &name,
            ResourceKind::Data,
            "configuration",
            ("application/json", render_config.clone()),
            bytes(&parse)?,
        )?;
        resources.push(resource(&format!("{name}.json"), artifact.clone(), "data"));
        let parser = operation(implementation, "parse", profile, &artifact, &render_config);
        let name = format!("validator-{index}");
        let validator = fixture.add(
            &name,
            &name,
            ResourceKind::Data,
            "format-validator",
            ("application/json", common.clone()),
            bytes(&parser)?,
        )?;
        resources.push(resource(&format!("{name}.json"), validator, "data"));
        parsers.push(parser);
    }
    let policy = bytes(
        &json!({"dimensions":["format_validity"],"equivalence":{"id":{"id":"site-exact-payload","version":"1.0.0","sha256":sha256(regen_core::PROFILES_BYTES)},
        "object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported","unicode":"scalar_exact","absence":"distinct_from_null",
        "record_order":"significant","multiplicity":"preserved","trivia":"significant","datetime":"typed_components","allowed_losses":[]},
        "inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parsers[0],"expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":false}),
    )?;
    let policy_artifact = fixture.add(
        "policy",
        "evaluation-policy",
        ResourceKind::Data,
        "evaluation-policy",
        ("application/json", common.clone()),
        policy.clone(),
    )?;
    resources.push(resource("policy.json", policy_artifact, "data"));
    let mut expected = Vec::new();
    let mut destinations = Vec::new();
    for output in outputs {
        let kind = if output.report {
            "report"
        } else {
            "primary_required"
        };
        let declaration = json!({"id":output.id,"role":output.id,"media_type":output.media_type,"profile":output.profile,"kind":kind,"maximum_bytes":limits.report_bytes});
        let name = format!("declaration-{}", expected.len());
        let artifact = fixture.add(
            &name,
            &name,
            ResourceKind::Data,
            "output-declaration",
            ("application/json", common.clone()),
            bytes(&declaration)?,
        )?;
        resources.push(resource(&format!("{name}.json"), artifact, "data"));
        expected.push(json!({"role":output.id,"kind":kind,"minimum":1,"maximum":1,"media_profiles":[{"media_type":output.media_type,"profile":output.profile}]}));
        destinations.push((output.id, output.destination));
    }
    let mut plan = json!({"format":"regen.build-plan/1","inputs":inputs,"nodes":[{"id":"site","kind":"adapter",
        "operation":operation(implementation,"render",&site::profile()?,&config,&config_binding),"inputs":ports,
        "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},"outputs":expected,"depends_on":[]}],
        "destinations":destinations.iter().map(|(id,path)|json!({"artifact_id":id,"relative_path":path})).collect::<Vec<_>>(),"limits":limits});
    let provisional = bytes(&plan)?;
    let document = Document::parse(&provisional, &limits)?;
    regen_build::wire::with_plan(&document, |typed| {
        plan["nodes"][0]["resources"]["closure_sha256"] = json!(
            regen_build::resource_closure_sha256(typed.nodes[0].resources)?
        );
        Ok(())
    })?;
    Ok(Prepared {
        fixture,
        plan: bytes(&plan)?,
        policy,
        destinations,
    })
}
impl Prepared {
    pub fn reader(&self) -> Result<BorrowedReader<'_>> {
        let mut reader = BorrowedReader::default();
        for blob in &self.fixture.blobs {
            reader.insert(&blob.artifact, &blob.bytes)?;
        }
        Ok(reader)
    }
}
