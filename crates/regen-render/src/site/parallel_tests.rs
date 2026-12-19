// SPDX-License-Identifier: Apache-2.0
//! Pages on worker threads: the same products and the same refusal as one
//! thread. The worker count of a build is set for the test's own thread
//! (`parallel::TEST_WORKERS`); a process sets it with `REGEN_SITE_WORKERS`.
use super::collection_tests::{COUNTS, PANIC_IN_WORKER};
use super::*;
use crate::html;
use std::sync::atomic::{AtomicUsize, Ordering};

type Outcome<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const TEMPLATE: &[u8] =
    br#"<!doctype html><html lang="en"><head><title>{{ page.title }}</title></head><body>
<nav>{% for link in navigation %}<a href="{{ link.path }}">{{ link.title }}</a>{% endfor %}</nav>
<main id="content"><h1>{{ page.title }}</h1><p>{{ page.description }}</p>
{% for paragraph in shared.paragraphs %}<p>{{ paragraph }}</p>{% endfor %}
{% if page.broken is defined and page.broken %}{{ page.broken.deeper }}{% endif %}
<a href="{{ page.next }}#content">Next</a></main></body></html>"#;

/// A failure planted on a page: one its worker meets while rendering, or one
/// the link check meets on the calling thread.
#[derive(Clone, Copy)]
enum Failure {
    Render,
    Link,
}

/// A site of `pages` pages; `failures` names pages that fail and how, and
/// `panic_at` a page whose rendering panics.
struct Site {
    config: Vec<u8>,
    data: Vec<(String, Vec<u8>)>,
}
impl Site {
    fn new(pages: usize, failures: &[(usize, Failure)], panic_at: Option<usize>) -> Outcome<Self> {
        let path = |i: usize| {
            if i == 0 {
                "/".to_owned()
            } else {
                format!("/p{i}/")
            }
        };
        let mut entries = Vec::new();
        let mut data = vec![
            ("en.json".to_owned(), br#"{"name":"English"}"#.to_vec()),
            (
                "shared.json".to_owned(),
                serde_json::to_vec(&serde_json::json!({"paragraphs": (0..6)
                    .map(|i| format!("The inspection describes the source and the observation {i}."))
                    .collect::<Vec<_>>()}))?,
            ),
        ];
        for i in 0..pages {
            let id = if panic_at == Some(i) {
                PANIC_IN_WORKER.to_owned()
            } else {
                format!("p{i}")
            };
            let slug = if i == 0 {
                String::new()
            } else {
                format!("p{i}")
            };
            let name = format!("p{i}.json");
            entries.push(serde_json::json!({"language":"en","translation_id":id,"slug":slug,"template":"page.html","data":name}));
            let mut page = serde_json::Map::new();
            page.insert("title".into(), format!("Article {i}").into());
            page.insert(
                "description".into(),
                format!("Notes on article {i}.").into(),
            );
            page.insert("next".into(), path((i + 1) % pages).into());
            match failures
                .iter()
                .find(|(at, _)| *at == i)
                .map(|(_, failure)| *failure)
            {
                Some(Failure::Render) => {
                    page.insert("broken".into(), "a string has no members".into());
                }
                Some(Failure::Link) => {
                    page.insert("next".into(), "/nowhere/".into());
                }
                None => {}
            }
            data.push((name, serde_json::to_vec(&page)?));
        }
        let config = serde_json::to_vec(
            &serde_json::json!({"format":"regen.site-config/1","site_id":"workers",
            "site":{"title":"Workers","base_url":"https://example.org","default_language":"en"},
            "languages":[{"code":"en","name":"English","direction":"ltr","data":"en.json"}],
            "pages":entries,"shared":"shared.json","assets":[],"mode":"deployed","adapted_origins":[]}),
        )?;
        Ok(Self { config, data })
    }

    /// Render with `workers` workers; the products in delivery order.
    fn render(&self, workers: usize, cancel: &dyn Cancellation) -> Result<Vec<(String, Vec<u8>)>> {
        self.render_parsed(workers, cancel, None)
    }
    fn render_parsed(
        &self,
        workers: usize,
        cancel: &dyn Cancellation,
        parser: Option<&dyn template::PageParser>,
    ) -> Result<Vec<(String, Vec<u8>)>> {
        self.render_template(workers, cancel, parser, TEMPLATE)
    }

    fn render_template(
        &self,
        workers: usize,
        cancel: &dyn Cancellation,
        parser: Option<&dyn template::PageParser>,
        source: &[u8],
    ) -> Result<Vec<(String, Vec<u8>)>> {
        Ok(self
            .render_site(workers, cancel, parser, source)?
            .products
            .into_iter()
            .map(|product| (product.destination, product.bytes))
            .collect())
    }

    fn render_site(
        &self,
        workers: usize,
        cancel: &dyn Cancellation,
        parser: Option<&dyn template::PageParser>,
        source: &[u8],
    ) -> Result<super::Site> {
        let identity = |id: &str, media, profile, bytes: &[u8]| {
            ArtifactStorage::capture(id, "source", media, profile, bytes)
        };
        let config = identity(
            "config",
            "application/json",
            BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA))?,
            &self.config,
        )?;
        let template = identity(
            "page",
            "text/x-tera",
            BindingStorage::new(
                "tera-pinned-renderer",
                "1.0.0",
                regen_core::sha256(regen_core::PROFILES_BYTES),
            )?,
            source,
        )?;
        let artifacts = self
            .data
            .iter()
            .enumerate()
            .map(|(i, (_, bytes))| {
                identity(
                    &format!("data-{i}"),
                    "application/json",
                    json_profile()?,
                    bytes,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let mut resources: Vec<_> = self
            .data
            .iter()
            .zip(&artifacts)
            .map(|((name, bytes), artifact)| Resource {
                name,
                kind: ResourceKind::Data,
                artifact,
                bytes,
            })
            .collect();
        resources.push(Resource {
            name: "page.html",
            kind: ResourceKind::Template,
            artifact: &template,
            bytes: source,
        });
        let mut products = Vec::new();
        parallel::TEST_WORKERS.set(Some(workers));
        let result = render_to(
            Resource {
                name: "site.json",
                kind: ResourceKind::Data,
                artifact: &config,
                bytes: &self.config,
            },
            &resources,
            &Generation::site(&Limits::bounded(), false),
            cancel,
            &mut |product| {
                products.push(product);
                Ok(())
            },
            parser,
        );
        parallel::TEST_WORKERS.set(None);
        result.map(|mut site| {
            site.products = products;
            site
        })
    }
}

fn refusal(error: &Error) -> String {
    format!(
        "{:?} {} {:?} {:?} {:?}",
        error.disposition, error.code, error.message, error.phase, error.offset
    )
}

/// One, two and eight workers give the same products in the same order.
#[test]
fn workers_deliver_the_same_pages_in_the_same_order() -> Outcome<()> {
    let site = Site::new(200, &[], None)?;
    let one = site.render(1, &regen_core::NeverCancel)?;
    assert_eq!(one.len(), 201);
    for workers in [2, 8] {
        COUNTS.take();
        let many = site.render(workers, &regen_core::NeverCancel)?;
        let counts = COUNTS.take();
        assert!(one == many, "{workers} workers");
        // A reservation survives until the consumer delivers the page.
        assert!(counts.reorder_pages <= workers, "{}", counts.reorder_pages);
        assert!(counts.reorder_bytes <= Limits::bounded().memory_bytes / 16);
        assert_eq!(counts.contexts.len(), 200);
        assert_eq!(counts.compilations, 1);
    }
    let site = Site::new(500, &[], None)?;
    COUNTS.take();
    let pages = site.render_template(
        8,
        &regen_core::NeverCancel,
        None,
        b"<!doctype html><title>{{ page.title }}</title>",
    )?;
    assert_eq!(pages.len(), 501);
    assert_eq!(COUNTS.take().compilations, 1);
    Ok(())
}

/// With several failing pages, every worker count reports the refusal a single
/// thread reports: that of the first failing page in route order, whether a
/// worker or the link check on the calling thread meets it.
#[test]
fn several_failing_pages_give_the_single_threaded_refusal() -> Outcome<()> {
    for (failures, first) in [
        (
            vec![
                (37, Failure::Render),
                (81, Failure::Link),
                (150, Failure::Render),
            ],
            "page.broken.deeper",
        ),
        (
            vec![
                (41, Failure::Link),
                (42, Failure::Render),
                (190, Failure::Link),
            ],
            "/nowhere/",
        ),
    ] {
        let site = Site::new(200, &failures, None)?;
        let expected = refusal(
            &site
                .render(1, &regen_core::NeverCancel)
                .err()
                .ok_or("one thread accepted the failing site")?,
        );
        // The first failure in route order: a worker's, then the calling thread's.
        assert!(expected.contains(first), "{expected}");
        for round in 0..20 {
            for workers in [2, 8] {
                let error = site
                    .render(workers, &regen_core::NeverCancel)
                    .err()
                    .ok_or("workers accepted the failing site")?;
                assert_eq!(
                    refusal(&error),
                    expected,
                    "round {round}, {workers} workers"
                );
            }
        }
    }
    Ok(())
}

/// A panic on a worker refuses the build; it never hangs it.
#[test]
fn a_panic_on_a_worker_is_a_refusal() -> Outcome<()> {
    let site = Site::new(60, &[], Some(23))?;
    for workers in [2, 8] {
        let error = site
            .render(workers, &regen_core::NeverCancel)
            .err()
            .ok_or("a panicking page was accepted")?;
        assert_eq!(error.code, "site_worker");
        assert!(
            error.message.contains("rendering stopped unexpectedly"),
            "{}",
            error.message
        );
    }
    Ok(())
}

#[test]
fn slow_first_page_uses_the_full_budget_without_other_in_flight_parses() -> Outcome<()> {
    use std::sync::atomic::AtomicU64;
    struct Pressure {
        live: AtomicU64,
        peak: AtomicU64,
        small: AtomicUsize,
        full: AtomicUsize,
    }
    impl template::PageParser for Pressure {
        fn html<'a>(
            &self,
            bytes: &'a [u8],
            id: &str,
            limits: &Limits,
            cancel: &dyn Cancellation,
        ) -> Result<html::HtmlDocument<'a>> {
            let reservation = limits.memory_bytes;
            let live = self.live.fetch_add(reservation, Ordering::SeqCst) + reservation;
            self.peak.fetch_max(live, Ordering::SeqCst);
            if reservation == Limits::bounded().memory_bytes {
                self.full.fetch_add(1, Ordering::SeqCst);
                assert_eq!(live, reservation);
            } else {
                self.small.fetch_add(1, Ordering::SeqCst);
                assert!(live <= Limits::bounded().memory_bytes / 16);
            }
            let result = html::page_parse(bytes, id, limits, cancel);
            self.live.fetch_sub(reservation, Ordering::SeqCst);
            result
        }
    }
    let pressure = Pressure {
        live: AtomicU64::new(0),
        peak: AtomicU64::new(0),
        small: AtomicUsize::new(0),
        full: AtomicUsize::new(0),
    };
    let site = Site::new(16, &[], None)?;
    let template = br#"<!doctype html><html><head><title>x</title></head><body>{% if page.title == "Article 0" %}{% for k in range(end=12000) %}<p>x</p>{% endfor %}{% else %}<p>x</p>{% endif %}</body></html>"#;
    let serial = site.render_template(1, &regen_core::NeverCancel, None, template)?;
    COUNTS.take();
    let ordered = site.render_template(8, &regen_core::NeverCancel, Some(&pressure), template)?;
    assert_eq!(COUNTS.take().compilations, 2);
    assert_eq!(ordered, serial);
    assert!(pressure.small.load(Ordering::SeqCst) > 0);
    assert!(pressure.full.load(Ordering::SeqCst) > 0);
    assert_eq!(
        pressure.peak.load(Ordering::SeqCst),
        Limits::bounded().memory_bytes
    );
    Ok(())
}

/// Cancellation stops every worker: the build ends with the cancellation.
#[test]
fn cancellation_stops_the_workers() -> Outcome<()> {
    struct InFlight(AtomicUsize, AtomicUsize);
    impl Cancellation for InFlight {
        fn is_cancelled(&self) -> bool {
            self.0.load(Ordering::Acquire) > 0
        }
    }
    impl template::PageParser for InFlight {
        fn html<'a>(
            &self,
            bytes: &'a [u8],
            id: &str,
            limits: &Limits,
            cancel: &dyn Cancellation,
        ) -> Result<html::HtmlDocument<'a>> {
            self.0.fetch_add(1, Ordering::Release);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !cancel.is_cancelled() && std::time::Instant::now() < deadline {
                std::thread::yield_now();
            }
            if cancel.is_cancelled() {
                self.1.fetch_add(1, Ordering::Release);
            }
            html::page_parse(bytes, id, limits, cancel)
        }
    }
    let live = InFlight(AtomicUsize::new(0), AtomicUsize::new(0));
    let site = Site::new(8, &[], None)?;
    let error = site
        .render_parsed(4, &live, Some(&live))
        .err()
        .ok_or("cancelled build accepted")?;
    assert_eq!(
        error.disposition,
        regen_core::contracts::Disposition::Cancelled
    );
    assert!(
        live.1.load(Ordering::Acquire) > 0,
        "no worker observed cancellation"
    );
    Ok(())
}

#[test]
fn rejected_compaction_delivers_the_rendered_page_and_reports_faults_in_route_order() -> Outcome<()>
{
    struct Faults {
        parse: String,
        relation: String,
    }
    impl template::PageParser for Faults {
        fn html<'a>(
            &self,
            bytes: &'a [u8],
            id: &str,
            limits: &Limits,
            cancel: &dyn Cancellation,
        ) -> Result<html::HtmlDocument<'a>> {
            html::page_parse(bytes, id, limits, cancel)
        }

        fn compacted<'a>(
            &self,
            bytes: &'a [u8],
            id: &str,
            limits: &Limits,
            cancel: &dyn Cancellation,
            accept: &mut dyn FnMut(&html::HtmlDocument<'_>) -> bool,
        ) -> Result<html::HtmlDocument<'a>> {
            let bytes = if id == self.parse {
                b"<p>No doctype"
            } else if id == self.relation {
                b"<!doctype html><title>Injected value</title><p>Different text"
            } else {
                bytes
            };
            let document = template::parse_compacted(bytes, id, limits, cancel)?;
            accept(&document);
            Ok(document)
        }
    }

    let cancel = &regen_core::NeverCancel;
    let mut site = Site::new(4, &[], None)?;
    let source =
        b"<!doctype html><title>Workers</title><!-- remove --><p   id='text'>Retain   me</p>";
    let plain = site.render_template(1, cancel, None, source)?;
    let mut config: serde_json::Value = serde_json::from_slice(&site.config)?;
    config
        .as_object_mut()
        .ok_or("missing configuration object")?
        .insert("minify".into(), serde_json::json!({"html": true}));
    site.config = serde_json::to_vec(&config)?;
    let faults = Faults {
        parse: artifact_id("index.html"),
        relation: artifact_id("p1/index.html"),
    };
    let ordered = site.render_site(4, cancel, Some(&faults), source)?;
    let serial = site.render_site(1, cancel, Some(&faults), source)?;
    assert!(
        ordered
            .products
            .iter()
            .map(|p| (&p.destination, &p.bytes))
            .eq(serial.products.iter().map(|p| (&p.destination, &p.bytes)))
    );
    let counts = ordered
        .processing
        .processors
        .get("html")
        .ok_or("missing page compaction")?;
    assert!(ordered.processing.records.is_empty());
    assert_eq!(counts.processed, 4);
    let destinations = counts
        .discarded
        .iter()
        .map(|notice| notice.path.as_str())
        .collect::<Vec<_>>();
    assert_eq!(destinations, ["index.html", "p1/index.html"]);
    for (product, (name, original)) in ordered.products.iter().zip(plain) {
        assert_eq!(product.destination, name);
        if destinations.contains(&name.as_str()) || name == "sitemap.xml" {
            assert_eq!(product.bytes, original);
        } else {
            assert_eq!(
                product.bytes,
                b"<!doctype html><title>Workers</title><p id='text'>Retain me</p>"
            );
        }
    }
    Ok(())
}
