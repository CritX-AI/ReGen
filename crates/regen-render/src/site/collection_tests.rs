// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::cell::RefCell;

#[derive(Default)]
pub(crate) struct Counts {
    pub(crate) compilations: usize,
    pub(crate) recorders: usize,
    pub(crate) origins: usize,
    pub(crate) projections: usize,
    pub(crate) encoders: usize,
    pub(crate) html_reparses: usize,
    /// The JSON length of every page context, in render order.
    pub(crate) contexts: Vec<u64>,
    /// The most pages started and not yet delivered by worker threads.
    pub(crate) reorder_pages: usize,
    /// The most bytes of rendered pages waiting for an earlier page.
    pub(crate) reorder_bytes: u64,
}
/// A page whose translation identifier is this panics on its worker.
pub(crate) const PANIC_IN_WORKER: &str = "panic-in-worker";
thread_local!(pub(crate) static COUNTS: RefCell<Counts> = RefCell::default());

#[test]
fn original_map_applies_the_complete_evidence_share_and_names_only_working_remedies() -> Result<()>
{
    let bytes = b"null";
    let artifact = ArtifactStorage::capture(
        "origin-source",
        "source",
        "application/json",
        json_profile()?,
        bytes,
    )?;
    let resource = Resource {
        name: "origin.json",
        kind: ResourceKind::Data,
        artifact: &artifact,
        bytes,
    };
    for (capacity, used, allowed, admits_large) in [
        (SiteCapacity::BoundedV2, 16 << 20, 16 << 20, true),
        (SiteCapacity::BoundedV2, 64 << 20, 16 << 20, true),
        (SiteCapacity::BoundedV2, 256 << 20, 16 << 20, false),
        (SiteCapacity::LargeV2, 256 << 20, 256 << 20, false),
    ] {
        let limits = capacity.limits();
        let generation = Generation::full(&limits);
        let document = Document::parse(bytes, &limits)?;
        let mut origins = BTreeMap::new();
        let visit = |origins: &mut BTreeMap<_, _>, budget: &mut OriginBudget| {
            original_map(
                document.root(),
                "",
                &resource,
                None,
                origins,
                budget,
                &limits,
            )
        };
        let mut budget = OriginBudget::new(generation.provenance_bytes());
        budget.used = allowed - 2048;
        visit(&mut origins, &mut budget)?;
        budget.used = used;
        let error = visit(&mut origins, &mut budget)
            .err()
            .ok_or_else(|| Error::invalid("test", "accepted an origin past the budget"))?;
        assert!(
            error.message.contains(&format!(
                "provenance_bytes: observed {} bytes; allowed {allowed} bytes",
                used + 2048
            )),
            "{error}"
        );
        assert_eq!(
            error.message.contains("--capacity large admits"),
            admits_large,
            "{error}"
        );
        assert_eq!(error.hint, Some(SUMMARY_HINT));
    }
    Ok(())
}

fn assert_no_collectors() {
    let n = COUNTS.take();
    assert_eq!(n.compilations, 1);
    assert_eq!(
        (n.origins, n.recorders, n.projections, n.encoders),
        (0, 0, 0, 0)
    );
}

#[test]
fn a_template_loop_shares_its_compilation_and_only_complete_collects() -> Result<()> {
    let config = br#"{"format":"regen.site-config/1","site_id":"loop","site":{"title":"Loop","base_url":"https://example.org","default_language":"en"},"languages":[{"code":"en","name":"English","direction":"ltr","data":"values.json"},{"code":"de","name":"German","direction":"ltr","data":"values.json"}],"pages":[{"language":"en","translation_id":"home","slug":"","template":"page.html","data":"values.json"},{"language":"de","translation_id":"home","slug":"","template":"page.html","data":"values.json"}],"shared":"values.json","assets":[],"mode":"deployed","adapted_origins":[]}"#;
    let values = br#"{"title":"Loop","description":"Numbers"}"#;
    let template = b"<!doctype html><html><head><title>{{ page.title }}</title></head><body>{% for n in range(end=512) %}{{ n }} {% endfor %}</body></html>";
    let identity =
        |id, media, profile, bytes| ArtifactStorage::capture(id, "source", media, profile, bytes);
    let c = identity(
        "config",
        "application/json",
        BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA))?,
        config,
    )?;
    let v = identity("values", "application/json", json_profile()?, values)?;
    let t = identity(
        "page",
        "text/x-tera",
        BindingStorage::new(
            "tera-pinned-renderer",
            "1.0.0",
            regen_core::sha256(regen_core::PROFILES_BYTES),
        )?,
        template,
    )?;
    let resources = [
        Resource {
            name: "values.json",
            kind: ResourceKind::Data,
            artifact: &v,
            bytes: values,
        },
        Resource {
            name: "page.html",
            kind: ResourceKind::Template,
            artifact: &t,
            bytes: template,
        },
    ];
    let build = |complete| {
        render_with(
            Resource {
                name: "site.json",
                kind: ResourceKind::Data,
                artifact: &c,
                bytes: config,
            },
            &resources,
            &Generation::site(&Limits::bounded(), complete),
            &regen_core::NeverCancel,
        )
    };
    COUNTS.take();
    let plain = build(provider::collects(b"\"none\"")?)?;
    assert_no_collectors();
    let cfg = Config::decode(config, &Limits::bounded(), &regen_core::NeverCancel)?;
    let planned = plan_outputs(&cfg, &resources, &Limits::bounded())?;
    assert!(
        planned
            .iter()
            .map(|p| &p.destination)
            .eq(plain.products.iter().map(|p| &p.destination))
    );
    let summary = build(provider::collects(b"\"summary\"")?)?;
    assert_no_collectors();
    assert!(
        plain
            .products
            .iter()
            .map(|p| &p.bytes)
            .eq(summary.products.iter().map(|p| &p.bytes))
    );
    let observed = build(provider::collects(b"\"complete\"")?)?;
    let n = COUNTS.take();
    assert_eq!(n.compilations, 1);
    assert_eq!((n.recorders, n.projections, n.encoders), (2, 2, 2));
    assert!(n.origins > 0);
    assert!(
        plain
            .products
            .iter()
            .any(|p| p.bytes.windows(8).any(|w| w == b"510 511 "))
    );
    assert!(
        plain
            .products
            .iter()
            .map(|p| (&p.destination, &p.bytes))
            .eq(observed.products.iter().map(|p| (&p.destination, &p.bytes)))
    );
    Ok(())
}

#[test]
fn a_plain_text_product_still_requires_explicit_safe_trust() -> Result<()> {
    let policy = template::Policy {
        context: template::OutputContext::PlainText,
        trusted_safe: false,
        environment: BTreeMap::new(),
        attributes: template::AttributePolicy::Deny,
    };
    let run = |source: &[u8]| {
        template::render_product(
            &[template::Resource {
                name: "page",
                artifact: "template",
                bytes: source,
            }],
            "page",
            template::ContextInput {
                bytes: br#"{"text":"<literal>"}"#,
                artifact: "data",
            },
            &policy,
            &Limits::bounded(),
            &regen_core::NeverCancel,
        )
    };
    assert_eq!(run(b"{{ text }}")?, b"<literal>");
    assert_eq!(
        run(b"{{ text | safe }}").err().map(|e| e.code),
        Some("untrusted_safe")
    );
    Ok(())
}

/// A site from a configuration and named files: `.html` files are templates,
/// files under `assets/` copied assets, every other file JSON data.
struct Fixture {
    config: Vec<u8>,
    identity: ArtifactStorage,
    files: Vec<(String, ResourceKind, ArtifactStorage, Vec<u8>)>,
}
impl Fixture {
    fn new(config: &str, files: &[(&str, &[u8])]) -> Result<Self> {
        let profiles = regen_core::sha256(regen_core::PROFILES_BYTES);
        let identity = ArtifactStorage::capture(
            "config",
            "source",
            "application/json",
            BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA))?,
            config.as_bytes(),
        )?;
        let files = files
            .iter()
            .enumerate()
            .map(|(index, (name, bytes))| {
                let template = std::path::Path::new(name)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("html"));
                let (kind, media, profile) = if template {
                    (
                        ResourceKind::Template,
                        "text/x-tera",
                        BindingStorage::new("tera-pinned-renderer", "1.0.0", &profiles)?,
                    )
                } else if name.starts_with("assets/") {
                    (
                        ResourceKind::Asset,
                        "text/css",
                        BindingStorage::new("asset-inventory-and-opaque-copy", "1.0.0", &profiles)?,
                    )
                } else {
                    (ResourceKind::Data, "application/json", json_profile()?)
                };
                let artifact = ArtifactStorage::capture(
                    &format!("file-{index}"),
                    "source",
                    media,
                    profile,
                    bytes,
                )?;
                Ok(((*name).to_owned(), kind, artifact, bytes.to_vec()))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            config: config.as_bytes().to_vec(),
            identity,
            files,
        })
    }
    fn resources(&self) -> Vec<Resource<'_>> {
        self.files
            .iter()
            .map(|(name, kind, artifact, bytes)| Resource {
                name,
                kind: *kind,
                artifact,
                bytes,
            })
            .collect()
    }
    fn config(&self) -> Resource<'_> {
        Resource {
            name: "site.json",
            kind: ResourceKind::Data,
            artifact: &self.identity,
            bytes: &self.config,
        }
    }
    /// Render at an evidence level as the provider selects it.
    fn build(&self, level: &[u8]) -> Result<Site> {
        render_with(
            self.config(),
            &self.resources(),
            &Generation::site(&Limits::bounded(), provider::collects(level)?),
            &regen_core::NeverCancel,
        )
    }
}

const LEVELS: [&[u8]; 3] = [b"\"none\"", b"\"summary\"", b"\"complete\""];

fn configuration(mode: &str, template: &str) -> String {
    format!(
        r#"{{"format":"regen.site-config/1","site_id":"values","site":{{"title":"Values","base_url":"https://example.org/docs","default_language":"en"}},"languages":[{{"code":"en","name":"English","direction":"ltr","data":"en.json"}},{{"code":"de","name":"Deutsch","direction":"ltr","data":"de.json"}}],"pages":[{{"language":"en","translation_id":"home","slug":"","template":"{template}","data":"home-en.json"}},{{"language":"de","translation_id":"home","slug":"","template":"{template}","data":"home-de.json"}},{{"language":"en","translation_id":"guide","slug":"guide","template":"{template}","data":"guide-en.json"}},{{"language":"de","translation_id":"guide","slug":"anleitung","template":"{template}","data":"guide-de.json"}}],"shared":"shared.json","root_context":"extra.json","assets":[{{"resource":"assets/style.css","destination":"assets/site.css"}}],"mode":"{mode}","adapted_origins":[]}}"#
    )
}

const VALUES_TEMPLATE: &[u8] = br#"<!doctype html><html lang="{{ language.code }}"><head><title>{{ page.title }}</title><link rel="stylesheet" href="{{ assets["assets/style.css"] }}"></head><body><h1 id="top">{{ project.title }} {{ page.title }}</h1><p>{{ page.description }} {{ site.name }} {{ shared.note }} {{ release }} {{ page.numbers | join(sep=",") }}</p><nav>{% for item in navigation %}<a href="{{ item.path }}">{{ item.title }}</a>{% endfor %}</nav>{% for other in alternates %}<a hreflang="{{ other.code }}" href="{{ other.path }}">{{ other.name }}</a>{% endfor %}<p>{{ translation_id }} {{ canonical_url }} {{ current_path }} {{ asset_base }} {{ site_root }}{% for language in languages %} {{ language.code }}{% endfor %}</p></body></html>"#;

fn values_fixture(mode: &str) -> Result<Fixture> {
    Fixture::new(
        &configuration(mode, "page.html"),
        &[
            ("page.html", VALUES_TEMPLATE),
            ("en.json", br#"{"name":"English site"}"#),
            ("de.json", b"{\"name\" : \"Deutsche Seite\"}\n"),
            ("shared.json", b"{\n  \"note\": \"\\u00e9 shared\"\n}\n"),
            ("extra.json", br#"{"release":"2.1","matrix":[1,2.5,-3]}"#),
            (
                "home-en.json",
                br#"{"title":"Home","description":"Start <here>","numbers":[1,2,3]}"#,
            ),
            (
                "home-de.json",
                br#"{"title":"Start","description":"Hier","numbers":[]}"#,
            ),
            (
                "guide-en.json",
                br#"{"title":"Guide","description":"Read & do","numbers":[0.5]}"#,
            ),
            (
                "guide-de.json",
                br#"{"title":"Anleitung","description":"Lesen","numbers":[9007199254740993]}"#,
            ),
            ("assets/style.css", b"h1{color:#000}"),
        ],
    )
}

/// Artifact pages read their context as values built once per site and
/// locale; their bytes and the context bounds equal a complete build's,
/// which writes and parses each context as JSON.
#[test]
fn context_values_render_the_bytes_and_lengths_of_the_json_context() -> Result<()> {
    for mode in ["deployed", "offline"] {
        let fixture = values_fixture(mode)?;
        let mut builds = Vec::new();
        for level in LEVELS {
            COUNTS.take();
            let site = fixture.build(level)?;
            let contexts = COUNTS.take().contexts;
            assert_eq!(contexts.len(), 4, "{mode}");
            builds.push((site, contexts));
        }
        let (first, rest) = builds.split_first().ok_or_else(|| invalid("no build"))?;
        let (plain, plain_contexts) = first;
        for (site, contexts) in rest {
            assert_eq!(contexts, plain_contexts, "{mode}: context lengths");
            assert!(
                plain
                    .products
                    .iter()
                    .map(|p| (&p.destination, &p.bytes))
                    .eq(site.products.iter().map(|p| (&p.destination, &p.bytes))),
                "{mode}: delivered bytes"
            );
        }
        let home = plain
            .products
            .iter()
            .find(|p| p.destination == "index.html")
            .map_or_else(String::new, |p| {
                String::from_utf8_lossy(&p.bytes).into_owned()
            });
        assert!(
            home.contains("Start &lt;here&gt;")
                && home.contains("2.1")
                && home.contains("é shared")
        );
    }
    Ok(())
}

fn replace_file(fixture: &mut Fixture, name: &str, bytes: Vec<u8>) -> Result<()> {
    let (_, _, artifact, stored) = fixture
        .files
        .iter_mut()
        .find(|f| f.0 == name)
        .ok_or_else(|| invalid("missing fixture file"))?;
    *artifact = ArtifactStorage::capture(
        artifact.id(),
        artifact.role(),
        artifact.media_type(),
        artifact.profile().clone(),
        &bytes,
    )?;
    *stored = bytes;
    Ok(())
}

#[test]
fn assembled_depth_is_checked_even_for_unused_page_data() -> Result<()> {
    for arrays in [62, 63] {
        let mut fixture = values_fixture("deployed")?;
        let data = format!(
            r#"{{"title":"Home","description":"Start","numbers":[],"unused":{}0{}}}"#,
            "[".repeat(arrays),
            "]".repeat(arrays)
        );
        replace_file(&mut fixture, "home-en.json", data.into_bytes())?;
        for level in LEVELS {
            let result = fixture.build(level);
            if arrays == 62 {
                result?;
            } else {
                let error = result.err().ok_or_else(|| invalid("accepted depth 65"))?;
                assert!(error.message.contains("JSON depth"), "{error}");
            }
        }
    }
    Ok(())
}

#[test]
fn sitemap_is_a_link_destination_but_not_a_fragment_inventory() -> Result<()> {
    let mut fixture = values_fixture("deployed")?;
    replace_file(&mut fixture, "page.html", br#"<!doctype html><html><head><title>Link</title></head><body><a href="{{ site_root }}sitemap.xml#missing">Map</a></body></html>"#.to_vec())?;
    for level in LEVELS {
        let error = fixture
            .build(level)
            .err()
            .ok_or_else(|| invalid("accepted missing sitemap fragment"))?;
        assert!(error.message.contains("sitemap.xml#missing"), "{error}");
    }
    Ok(())
}

/// Every installable product reaches the caller as soon as it is formed; a
/// later cross-page refusal still refuses the whole site.
#[test]
fn checked_pages_are_delivered_before_the_cross_page_check_refuses() -> Result<()> {
    let broken = br#"<!doctype html><html><head><title>{{ page.title }}</title></head><body><a href="{{ site_root }}guide/#absent">Guide</a></body></html>"#;
    let mut fixture = values_fixture("deployed")?;
    for (name, _, artifact, bytes) in &mut fixture.files {
        if name == "page.html" {
            *bytes = broken.to_vec();
            *artifact = ArtifactStorage::capture(
                artifact.id(),
                "source",
                "text/x-tera",
                artifact.profile().clone(),
                broken,
            )?;
        }
    }
    let mut delivered = Vec::new();
    let refused = render_to(
        fixture.config(),
        &fixture.resources(),
        &Generation::site(&Limits::bounded(), false),
        &regen_core::NeverCancel,
        &mut |product| {
            delivered.push(product.destination);
            Ok(())
        },
        None,
    )
    .err()
    .map_or_else(String::new, |e| e.message);
    assert!(
        refused.contains("rendered fragment is outside declared site inventory"),
        "{refused}"
    );
    assert!(delivered.len() >= 4, "{delivered:?}");
    Ok(())
}

/// The evidence-free guard and the recorder admit and refuse at the same
/// depth and frame count, so a template at a bound gets the same outcome at
/// every level.
#[test]
fn depth_and_frame_bounds_give_the_same_outcome_at_every_level() -> Result<()> {
    let nested = |open: &str, close: &str, levels: usize| {
        format!(
            "<!doctype html><html><head><title>t</title></head><body>{}<p>{{{{ page.title }}}}</p>{}</body></html>",
            open.repeat(levels),
            close.repeat(levels)
        )
    };
    for (open, close, range) in [
        ("{% if true %}", "{% endif %}", 20..80),
        ("{% for item in [1] %}", "{% endfor %}", 20..40),
    ] {
        let mut outcomes = BTreeSet::new();
        for levels in range {
            let template = nested(open, close, levels);
            let mut fixture = values_fixture("deployed")?;
            for (name, _, artifact, bytes) in &mut fixture.files {
                if name == "page.html" {
                    *bytes = template.as_bytes().to_vec();
                    *artifact = ArtifactStorage::capture(
                        artifact.id(),
                        "source",
                        "text/x-tera",
                        artifact.profile().clone(),
                        template.as_bytes(),
                    )?;
                }
            }
            let results: Vec<_> = LEVELS
                .iter()
                .map(|level| fixture.build(level).err().map(|e| e.message))
                .collect();
            let refused = results.first().is_some_and(Option::is_some);
            assert!(
                results.iter().all(|r| r.is_some() == refused),
                "{open} x{levels}: {results:?}"
            );
            outcomes.insert(refused);
        }
        // The range crosses the bound: some depths render, some are refused.
        assert_eq!(outcomes.len(), 2, "{open}");
    }
    Ok(())
}

/// The same bounds over every depth and frame count near them: templates
/// nested `levels` deep with each kind of innermost node, and include chains
/// ending in an empty or a non-empty template, render or are refused alike
/// without a trace and with the recorder.
#[test]
fn the_guard_and_the_recorder_refuse_at_the_same_depth_and_frame() {
    const HEAD: &str = "<!doctype html><html><head><title>t</title></head><body>";
    const TAIL: &str = "</body></html>";
    let policy = template::Policy {
        context: template::OutputContext::HtmlText,
        trusted_safe: false,
        environment: BTreeMap::new(),
        attributes: template::AttributePolicy::SafeQuotedSite,
    };
    let limits = Limits::bounded();
    let context = template::ContextInput {
        bytes: br#"{"v":"value"}"#,
        artifact: "context",
    };
    let outcome = |sources: &[(String, String)], entry: &str| {
        let resources: Vec<_> = sources
            .iter()
            .map(|(name, bytes)| template::Resource {
                name,
                artifact: name,
                bytes: bytes.as_bytes(),
            })
            .collect();
        let plain = template::render_product(
            &resources,
            entry,
            context,
            &policy,
            &limits,
            &regen_core::NeverCancel,
        )
        .is_ok();
        let recorded = template::render(
            &resources,
            entry,
            context,
            &policy,
            None,
            &limits,
            &regen_core::NeverCancel,
        )
        .is_ok();
        (plain, recorded)
    };
    let mut seen = BTreeSet::new();
    for levels in 20..70 {
        for inner in [
            "",
            "x",
            "{{ v }}",
            "{% if true %}y{% endif %}",
            "{% set w = 1 %}",
        ] {
            let source = format!(
                "{HEAD}{}{inner}{}{TAIL}",
                "{% if true %}".repeat(levels),
                "{% endif %}".repeat(levels)
            );
            let (plain, recorded) = outcome(&[("page.html".into(), source)], "page.html");
            assert_eq!(plain, recorded, "depth {levels} {inner}");
            seen.insert(("depth", plain));
        }
    }
    for levels in 28..36 {
        for innermost in ["", "y", "{{ v }}"] {
            let mut sources = vec![("c0.html".to_owned(), innermost.to_owned())];
            for i in 1..=levels {
                let include = format!("{{% include \"c{}.html\" %}}", i - 1);
                sources.push((
                    format!("c{i}.html"),
                    if i == levels {
                        format!("{HEAD}{include}{TAIL}")
                    } else {
                        include
                    },
                ));
            }
            let (plain, recorded) = outcome(&sources, &format!("c{levels}.html"));
            assert_eq!(plain, recorded, "frames {levels} {innermost:?}");
            seen.insert(("frames", plain));
        }
    }
    assert_eq!(seen.len(), 4, "{seen:?}");
}

const COMPACTION_SITE: &str = r#"{"format":"regen.site-config/1","site_id":"offsets","site":{"title":"Offsets","base_url":"https://example.org","default_language":"en"},"languages":[{"code":"en","name":"English","direction":"ltr","data":"values.json"}],"pages":[{"language":"en","translation_id":"home","slug":"","template":"page.html","data":"values.json"}],"shared":"values.json","assets":[],"mode":"deployed","adapted_origins":[],"minify":{"html":true}}"#;

fn assert_processing_record(
    records: &[processing::Record],
    original: &[u8],
    delivered: &[u8],
    limits: &Limits,
) -> Result<()> {
    #[derive(serde::Serialize)]
    struct Companion<'a> {
        format: &'static str,
        package_sha256: &'a str,
        products: &'a [processing::Record],
    }
    let encoded = serde_json::to_vec(&Companion {
        format: processing::FORMAT,
        package_sha256: &regen_core::sha256(b"test package"),
        products: records,
    })
    .map_err(|error| invalid(error.to_string()))?;
    regen_build::validate_report_schema(processing::SCHEMA, &encoded, limits)?;

    let [record] = records else {
        return Err(invalid("expected one page processing record"));
    };
    assert_eq!(record.path, "index.html");
    assert_eq!(record.processor, "html");
    let mut replay = Vec::new();
    let mut previous = 0;
    for edit in &record.edits {
        replay.extend_from_slice(
            original
                .get(previous..edit.start)
                .ok_or_else(|| invalid("invalid page edit start"))?,
        );
        replay.extend_from_slice(edit.replacement.as_bytes());
        previous = edit.end;
    }
    replay.extend_from_slice(
        original
            .get(previous..)
            .ok_or_else(|| invalid("invalid page edit end"))?,
    );
    assert_eq!(replay, delivered);
    assert_eq!(record.input.sha256, regen_core::sha256(original));
    assert_eq!(record.delivered.sha256, regen_core::sha256(delivered));
    Ok(())
}

#[test]
fn compacted_page_report_and_edits_point_to_the_delivered_bytes() -> Result<()> {
    fn html(site: &Site) -> Result<&[u8]> {
        site.products
            .iter()
            .find(|product| product.destination == "index.html")
            .map(|product| product.bytes.as_slice())
            .ok_or_else(|| invalid("missing rendered page"))
    }

    let source = br#"<!doctype html><title>Offsets</title><!-- removed --><h1   id="top"  >{{ page.title }}</h1>"#;
    let fixture = Fixture::new(
        COMPACTION_SITE,
        &[
            (
                "values.json",
                br#"{"title":"Two   words","description":"Offset mapping"}"#,
            ),
            ("page.html", source),
        ],
    )?;
    let limits = Limits::bounded();
    let generation = Generation::site(&limits, false).for_preview();
    let original = render_with(
        fixture.config(),
        &fixture.resources(),
        &generation,
        &regen_core::NeverCancel,
    )?;
    let complete = fixture.build(b"\"complete\"")?;
    let original = html(&original)?;
    let delivered = html(&complete)?;
    assert_eq!(
        delivered,
        br#"<!doctype html><title>Offsets</title><h1 id="top">Two words</h1>"#
    );
    assert_processing_record(&complete.processing.records, original, delivered, &limits)?;

    let member = complete
        .members
        .iter()
        .find(|product| product.destination.starts_with("regen-site-pages/"))
        .ok_or_else(|| invalid("missing page report"))?;
    let report = page_report::decode(&member.bytes, &limits)?;
    let page = report
        .get("page")
        .ok_or_else(|| invalid("missing reported page"))?;
    let offsets = |node: &serde_json::Value, start: &str, end: &str| -> Result<_> {
        let offset = |key: &str| {
            node.get(key)
                .and_then(serde_json::Value::as_u64)
                .and_then(|offset| usize::try_from(offset).ok())
                .ok_or_else(|| invalid("missing output offset"))
        };
        Ok(offset(start)?..offset(end)?)
    };
    let elements = page
        .get("elements")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| invalid("missing reported elements"))?;
    let slices = elements
        .iter()
        .map(|node| {
            delivered
                .get(offsets(node, "output_start", "output_end")?)
                .ok_or_else(|| invalid("element range escaped delivered bytes"))
        })
        .collect::<Result<Vec<_>>>()?;
    let tag: &[u8] = br#"<h1 id="top">"#;
    let text: &[u8] = b"Two words";
    assert!(slices.contains(&tag));
    assert!(slices.contains(&text));
    let observations = page
        .pointer("/rendering/observations")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| invalid("missing reported observations"))?;
    let mut boundary = 0;
    for emit in observations
        .iter()
        .filter(|node| node.get("event").and_then(serde_json::Value::as_str) == Some("emit"))
    {
        let range = offsets(emit, "start", "end")?;
        assert_eq!(range.start, boundary);
        assert!(delivered.get(range.clone()).is_some());
        boundary = range.end;
    }
    assert_eq!(boundary, delivered.len());
    Ok(())
}

#[test]
fn only_css_that_can_reach_compacted_text_disables_text_whitespace() -> Result<()> {
    let config = COMPACTION_SITE.replace(
        "\"assets\":[]",
        r#""assets":[{"resource":"assets/style.css","destination":"assets/style.css"}]"#,
    );
    let source = b"<!doctype html><title>Whitespace</title><p   id='text'>Retain   me</p>";
    for (css, text) in [
        ("pre { white-space: pre-wrap }", "Retain me"),
        ("p { white-space: pre-line }", "Retain   me"),
    ] {
        let fixture = Fixture::new(
            &config,
            &[
                (
                    "values.json",
                    br#"{"title":"Whitespace","description":"Whitespace guard"}"#,
                ),
                ("page.html", source),
                ("assets/style.css", css.as_bytes()),
            ],
        )?;
        let site = fixture.build(b"\"none\"")?;
        assert!(site.processing.records.is_empty());
        let page = site
            .products
            .iter()
            .find(|product| product.destination == "index.html")
            .ok_or_else(|| invalid("missing rendered page"))?;
        assert_eq!(
            page.bytes,
            format!("<!doctype html><title>Whitespace</title><p id='text'>{text}</p>").as_bytes()
        );
        assert_eq!(
            site.processing
                .guards
                .first()
                .map(|guard| guard.path.as_str()),
            (text == "Retain   me").then_some("assets/style.css"),
        );
    }
    Ok(())
}
