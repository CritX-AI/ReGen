// SPDX-License-Identifier: Apache-2.0
//! The pages of a build without a record, rendered and checked on worker
//! threads. The calling thread prepares each page in route order (its locale,
//! navigation and members), workers parse its data, render it, and check its
//! HTML before and after any compaction. The calling thread takes the results
//! back in route order for links, output totals and delivery to the host's
//! sink. A refusal is the one the first failing page in route order gives,
//! whichever worker finished first.
#[cfg(test)]
use super::collection_tests;
use super::{
    BTreeMap, Cancellation, Config, Data, DataFormat, Error, HTML, Limits, Page, PageMembers,
    PageValue, Product, Resource, ResourceKind, Result, Route, Values, account, check, copies,
    data_json, deliverable, invalid, links, page_document, page_profile, page_stage, processing,
    product, routes, template,
};
use std::{
    panic::{self, AssertUnwindSafe},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

/// The variable that sets the number of workers of a process, read once:
/// 1 to 8; anything else selects the default. Tests and measurements use it.
pub(super) const WORKERS_VARIABLE: &str = "REGEN_SITE_WORKERS";
/// The most workers a build starts.
pub(super) const MAXIMUM_WORKERS: usize = 8;

#[cfg(test)]
thread_local!(
    /// A worker count for the builds the current test thread starts.
    pub(crate) static TEST_WORKERS: std::cell::Cell<Option<usize>> =
        const { std::cell::Cell::new(None) }
);

/// The workers for `pages` pages: the available parallelism, at most 8 and
/// never more than the pages. One worker is the single-threaded path.
pub(super) fn workers(pages: usize) -> usize {
    static SELECTED: OnceLock<usize> = OnceLock::new();
    #[cfg(test)]
    if let Some(selected) = TEST_WORKERS.with(std::cell::Cell::get) {
        return selected.clamp(1, MAXIMUM_WORKERS).min(pages).max(1);
    }
    let selected = *SELECTED.get_or_init(|| {
        std::env::var(WORKERS_VARIABLE)
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|n| (1..=MAXIMUM_WORKERS).contains(n))
            .unwrap_or_else(|| {
                std::thread::available_parallelism()
                    .map_or(1, usize::from)
                    .min(MAXIMUM_WORKERS)
            })
    });
    selected.min(pages).max(1)
}

/// Cancellation the workers observe: the calling thread sets it when the
/// build's own cancellation fires or the build stops early.
#[derive(Default)]
struct Relay(AtomicBool);
impl Cancellation for Relay {
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// What every page of the build reads.
pub(super) struct Inputs<'r, 'a> {
    pub(super) config: &'r Config,
    pub(super) routes: &'r [Route],
    pub(super) pages: &'r BTreeMap<(&'r str, &'r str), &'r Page>,
    pub(super) names: &'r BTreeMap<&'r str, &'r Resource<'a>>,
    pub(super) titles: &'r BTreeMap<&'r str, String>,
    pub(super) documents: &'r BTreeMap<&'r str, Data<'r>>,
    pub(super) localized: &'r BTreeMap<&'r str, Vec<&'r Route>>,
    pub(super) translations: &'r BTreeMap<&'r str, Vec<&'r Route>>,
    pub(super) placement: &'r copies::Placement<'r>,
    pub(super) serving_base: &'r str,
    pub(super) templates: &'r [template::Resource<'r>],
    pub(super) policy: &'r template::Policy,
    pub(super) text_policy: &'r template::Policy,
    pub(super) link_context: &'r links::Context<'r>,
    pub(super) limits: &'r Limits,
    pub(super) output_limits: &'r Limits,
    pub(super) document_memory: u64,
    pub(super) context_bound: u64,
    pub(super) parser: Option<&'r dyn template::PageParser>,
    pub(super) compact_html: Option<crate::html::compact::Options>,
}

/// What the pages change: the cross-page fragment record and the totals.
pub(super) struct Outputs<'o> {
    pub(super) fragments: &'o mut links::Fragments,
    pub(super) produced: &'o mut usize,
    pub(super) output_bytes: &'o mut u64,
    pub(super) deliver: &'o mut dyn FnMut(Product) -> Result<()>,
    pub(super) processing: &'o mut processing::Processing,
}

/// One page, prepared in route order.
struct Job<'r> {
    exclusive: bool,
    index: usize,
    route: &'r Route,
    template: &'r str,
    html: bool,
    values: Arc<Values>,
    cache: Option<ValueCache>,
    members: Members<'r>,
    data: PageData<'r>,
}
/// A page's own context members, owned by its job.
struct Members<'r> {
    translation_id: &'r str,
    canonical: &'r str,
    current_path: String,
    alternates: Vec<serde_json::Value>,
}
enum PageData<'r> {
    /// Parsed on the calling thread: data the build keeps for every page.
    Kept(PageValue),
    /// Parsed by the worker.
    Source {
        name: &'r str,
        bytes: &'r [u8],
        format: DataFormat,
    },
}
/// A rendered page and its context's JSON length, or the page's refusal.
type ValueCache = (std::sync::Weak<Values>, Values);
struct RenderedPage {
    rendering: template::Rendered,
    context_bytes: u64,
    cache: Option<ValueCache>,
    processing: Option<page_stage::Outcome>,
}
type Outcome = Result<RenderedPage>;
struct Done {
    index: usize,
    outcome: Outcome,
}
/// What workers share: the compiled templates, the bounds and the parser.
struct Shared<'s, 'r> {
    limits: &'r Limits,
    document_memory: u64,
    context_bound: u64,
    parser: Option<&'r dyn template::PageParser>,
    compact_html: Option<crate::html::compact::Options>,
    normal: Engines<'s>,
    exclusive: Engines<'s>,
    slice: &'s Limits,
    relay: &'s Relay,
    result_share: u64,
}

#[derive(Default)]
struct Engines<'a> {
    html: OnceLock<template::Environment<'a>>,
    text: OnceLock<template::Environment<'a>>,
}
impl<'s> Shared<'s, '_> {
    fn engine(&self, exclusive: bool, html: bool) -> &OnceLock<template::Environment<'s>> {
        let engines = if exclusive {
            &self.exclusive
        } else {
            &self.normal
        };
        if html { &engines.html } else { &engines.text }
    }
}

/// Render the pages of `inputs.routes` on `workers` threads, starting with
/// `values` (the site's values, no locale set yet), and deliver them in route
/// order. Each dispatched page reserves a slice through ordered delivery,
/// including parsing and the checked tree. A page that cannot fit runs alone.
pub(super) fn render(
    inputs: &Inputs<'_, '_>,
    values: Values,
    workers: usize,
    cancel: &dyn Cancellation,
    outputs: &mut Outputs<'_>,
) -> Result<()> {
    // Reserve working space and result space separately. A queued DOM keeps
    // its result reservation even after its worker is free.
    let result_share = inputs.limits.memory_bytes / 16 / workers as u64;
    let slice = Limits {
        memory_bytes: (inputs.limits.memory_bytes / 2 / workers as u64).max(1),
        output_bytes: inputs.limits.output_bytes.min(result_share / 2).max(1),
        ..*inputs.limits
    };
    let relay = Relay::default();
    let shared = Shared {
        limits: inputs.limits,
        document_memory: inputs.document_memory,
        context_bound: inputs.context_bound,
        parser: inputs.parser,
        compact_html: inputs.compact_html,
        normal: Engines::default(),
        exclusive: Engines::default(),
        slice: &slice,
        result_share,
        relay: &relay,
    };
    let (jobs, queue) = mpsc::channel::<Job<'_>>();
    let queue = Mutex::new(queue);
    let (done, results) = mpsc::channel::<Option<Done>>();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let done = done.clone();
            let (queue, shared) = (&queue, &shared);
            std::thread::Builder::new()
                .spawn_scoped(scope, move || {
                    worker_guard(&done, || work(queue, &done, shared));
                })
                .map_err(|error| {
                    Error::new(
                        regen_core::contracts::Disposition::ProviderError,
                        "site_worker",
                        format!("cannot start a page worker: {error}"),
                    )
                })?;
        }
        drop(done);
        let mut driver = Driver {
            inputs,
            shared: &shared,
            values,
            snapshot: None,
            caches: Vec::with_capacity(workers),
            cached_language: None,
            cached_dir: None,
            navigation: Vec::new(),
            jobs: Some(jobs),
            results,
            buffer: BTreeMap::new(),
            buffered: 0,
            dispatched: 0,
            next: 0,
            window: workers,
            share: slice.memory_bytes,
            exclusive: false,
        };
        let result = driver.run(cancel, outputs);
        // Stop the workers: no further page, and the current one is cancelled
        // when the build stops early.
        driver.jobs = None;
        if result.is_err() {
            relay.0.store(true, Ordering::Relaxed);
        }
        result
    })
}

fn worker_guard(done: &mpsc::Sender<Option<Done>>, work: impl FnOnce()) {
    if panic::catch_unwind(AssertUnwindSafe(work)).is_err() {
        let _ = done.send(None);
    }
}

fn next_done(results: &mpsc::Receiver<Option<Done>>, cancel: &dyn Cancellation) -> Result<Done> {
    loop {
        check(cancel)?;
        match results.recv_timeout(Duration::from_millis(20)) {
            Ok(Some(done)) => return Ok(done),
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => return Err(stopped_workers()),
        }
    }
}

#[test]
fn cancellation_precedes_an_already_queued_result_and_an_outer_panic_signals_stop() -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let relay = Relay::default();
    tx.send(Some(Done {
        index: 0,
        outcome: Err(stopped_workers()),
    }))
    .map_err(|error| invalid(error.to_string()))?;
    relay.0.store(true, Ordering::Relaxed);
    assert!(
        matches!(next_done(&rx, &relay), Err(e) if e.disposition == regen_core::contracts::Disposition::Cancelled)
    );
    relay.0.store(false, Ordering::Relaxed);
    assert_eq!(next_done(&rx, &relay)?.index, 0);
    worker_guard(&tx, || {
        panic::resume_unwind(Box::new("outside page rendering"))
    });
    assert!(matches!(rx.try_recv(), Ok(None)));
    Ok(())
}

fn work(
    queue: &Mutex<mpsc::Receiver<Job<'_>>>,
    done: &mpsc::Sender<Option<Done>>,
    shared: &Shared<'_, '_>,
) {
    loop {
        let job = queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .recv();
        let Ok(job) = job else { return };
        let index = job.index;
        let destination = job.route.destination.clone();
        let outcome = panic::catch_unwind(AssertUnwindSafe(|| render_page(job, shared)))
            .unwrap_or_else(|_| {
                Err(Error::new(
                    regen_core::contracts::Disposition::ProviderError,
                    "site_worker",
                    format!("page {destination}: rendering stopped unexpectedly"),
                ))
            });
        if done.send(Some(Done { index, outcome })).is_err() {
            return;
        }
    }
}

struct ResultParser<'a> {
    selected: Option<&'a dyn template::PageParser>,
    bytes: u64,
}
impl ResultParser<'_> {
    fn limits(&self, length: usize, limits: &Limits) -> Result<Limits> {
        let memory_bytes = self
            .bytes
            .checked_sub((length as u64).saturating_mul(2))
            .filter(|n| *n != 0)
            .ok_or_else(|| Error::limit("page result reservation"))?;
        Ok(Limits {
            memory_bytes: memory_bytes.min(limits.memory_bytes),
            ..*limits
        })
    }
}

impl template::PageParser for ResultParser<'_> {
    fn html<'a>(
        &self,
        bytes: &'a [u8],
        id: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<crate::html::HtmlDocument<'a>> {
        let bounded = self.limits(bytes.len(), limits)?;
        match self.selected {
            Some(parser) => parser.html(bytes, id, &bounded, cancel),
            None => crate::html::page_parse(bytes, id, &bounded, cancel),
        }
    }

    fn compacted<'a>(
        &self,
        bytes: &'a [u8],
        id: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        accept: &mut dyn FnMut(&crate::html::HtmlDocument<'_>) -> bool,
    ) -> Result<crate::html::HtmlDocument<'a>> {
        let bounded = self.limits(bytes.len(), limits)?;
        if let Some(parser) = self.selected {
            parser.compacted(bytes, id, &bounded, cancel, accept)
        } else {
            let document = template::parse_compacted(bytes, id, &bounded, cancel)?;
            accept(&document);
            Ok(document)
        }
    }
}

/// The work of one page on a worker: its data, its context, its rendering
/// with the insertion check and the parse of the result.
fn render_page(job: Job<'_>, shared: &Shared<'_, '_>) -> Outcome {
    let limits = if job.exclusive {
        shared.limits
    } else {
        shared.slice
    };
    let cancel = shared.relay as &dyn Cancellation;
    #[cfg(test)]
    if job.route.translation_id == collection_tests::PANIC_IN_WORKER {
        panic::resume_unwind(Box::new("injected in a worker"));
    }
    let page = match job.data {
        PageData::Kept(value) => value,
        PageData::Source {
            name,
            bytes,
            format,
        } => {
            let json = if format == DataFormat::Json {
                std::borrow::Cow::Borrowed(bytes)
            } else {
                std::borrow::Cow::Owned(data_json(format, name, bytes, limits, cancel)?)
            };
            let page_budget = (shared.limits.memory_bytes / 8)
                .saturating_sub(shared.document_memory)
                .min(limits.memory_bytes / 8);
            let document = page_document(
                name,
                &json,
                limits,
                limits.memory_bytes / 8 - page_budget,
                cancel,
            )?;
            PageValue::new(json.len(), &document, cancel)?
        }
    };
    let version = Arc::downgrade(&job.values);
    let mut values = job
        .cache
        .filter(|(old, _)| old.ptr_eq(&version))
        .map_or_else(|| Values::clone(&job.values), |(_, values)| values);
    let members = PageMembers {
        translation_id: job.members.translation_id,
        canonical_url: job.members.canonical,
        current_path: &job.members.current_path,
        alternates: &job.members.alternates,
    };
    let engine = shared
        .engine(job.exclusive, job.html)
        .get()
        .ok_or_else(|| invalid("page templates are not compiled"))?;
    let (context, context_bytes) = values.page(
        &members,
        page,
        limits,
        engine.context_storage_limit(shared.limits),
    )?;
    if context_bytes > shared.context_bound {
        return Err(Error::limit(format!(
            "page {} generated context is {context_bytes} bytes; the selected capacity allows {}",
            job.route.destination, shared.context_bound
        )));
    }
    let bounded = ResultParser {
        selected: shared.parser,
        bytes: shared.result_share,
    };
    let parser = if job.exclusive {
        shared.parser
    } else {
        Some(&bounded as &dyn template::PageParser)
    };
    let (rendering, processing) = page_stage::Page {
        route: job.route,
        artifact: &super::artifact_id(&job.route.destination),
        parser,
        limits,
        cancel,
        bounded: !job.exclusive,
    }
    .render_artifact(
        engine,
        (job.template, context, context_bytes),
        shared.compact_html,
    )?;
    Ok(RenderedPage {
        rendering,
        context_bytes,
        cache: (!job.exclusive).then_some((version, values)),
        processing,
    })
}

/// The calling thread's side: pages prepared in route order, results taken
/// back in route order.
struct Driver<'s, 'r, 'a> {
    inputs: &'s Inputs<'r, 'a>,
    shared: &'s Shared<'s, 'r>,
    values: Values,
    snapshot: Option<Arc<Values>>,
    // At most one reusable context per reserved lane; full-budget work
    // starts only after active, queued and idle lane contexts are released.
    caches: Vec<ValueCache>,
    cached_language: Option<&'r str>,
    cached_dir: Option<&'r str>,
    navigation: Vec<serde_json::Value>,
    jobs: Option<mpsc::Sender<Job<'r>>>,
    results: mpsc::Receiver<Option<Done>>,
    buffer: BTreeMap<usize, Outcome>,
    /// Bytes of rendered pages that wait for an earlier page.
    buffered: u64,
    dispatched: usize,
    next: usize,
    window: usize,
    share: u64,
    exclusive: bool,
}
impl<'r> Driver<'_, 'r, '_> {
    fn lane_context_limit(&self, html: bool) -> u64 {
        self.shared
            .engine(false, html)
            .get()
            .map_or(u64::MAX, |engine| {
                engine.context_storage_limit(self.shared.limits)
            })
    }

    fn run(&mut self, cancel: &dyn Cancellation, outputs: &mut Outputs<'_>) -> Result<()> {
        let routes = self.inputs.routes;
        let mut prepare_error = None;
        while self.next < routes.len() {
            check(cancel)?;
            let window = if self.exclusive { 1 } else { self.window };
            while prepare_error.is_none() && self.dispatched - self.next < window {
                let Some(route) = routes.get(self.dispatched) else {
                    break;
                };
                match self.prepare(self.dispatched, route, cancel) {
                    Ok(job) => {
                        self.jobs
                            .as_ref()
                            .ok_or_else(stopped_workers)?
                            .send(job)
                            .map_err(|unsent| {
                                drop(unsent);
                                stopped_workers()
                            })?;
                        self.dispatched += 1;
                        #[cfg(test)]
                        collection_tests::COUNTS.with_borrow_mut(|n| {
                            n.reorder_pages = n.reorder_pages.max(self.dispatched - self.next);
                        });
                    }
                    Err(error) => prepare_error = Some(error),
                }
            }
            if self.next == self.dispatched {
                let error = prepare_error.take().ok_or_else(stopped_workers)?;
                if error.code == "site_worker_share" && !self.exclusive {
                    self.caches.clear();
                    self.exclusive = true;
                    continue;
                }
                return Err(error);
            }
            if !self.buffer.contains_key(&self.next) {
                self.receive(cancel)?;
                continue;
            }
            if !self.exclusive
                && self
                    .buffer
                    .get(&self.next)
                    .is_some_and(|r| matches!(r, Err(e) if e.disposition == regen_core::contracts::Disposition::LimitExceeded))
            {
                // Discard later speculative trees and release every worker
                // reservation before retrying this page at the selected limits.
                while self.buffer.len() < self.dispatched - self.next {
                    self.receive(cancel)?;
                }
                self.buffer.clear();
                self.caches.clear();
                self.buffered = 0;
                self.dispatched = self.next;
                self.exclusive = true;
                prepare_error = None;
                continue;
            }
            self.deliver(cancel, outputs)?;
            self.exclusive = self.exclusive
                && routes.get(self.next).is_some_and(|route| {
                    self.cached_language == Some(route.language.as_str())
                        && self.values.shared_storage()
                            > self.lane_context_limit(route.media_type == HTML)
                });
        }
        Ok(())
    }

    /// Wait for one result, observing the build's cancellation meanwhile.
    fn receive(&mut self, cancel: &dyn Cancellation) -> Result<()> {
        let Done { index, outcome } = next_done(&self.results, cancel)?;
        if let Ok(page) = &outcome {
            self.buffered = self
                .buffered
                .saturating_add(page.rendering.bytes.len() as u64);
        }
        #[cfg(test)]
        collection_tests::COUNTS
            .with_borrow_mut(|n| n.reorder_bytes = n.reorder_bytes.max(self.buffered));
        self.buffer.insert(index, outcome);
        Ok(())
    }

    /// Check and deliver every page whose predecessors are delivered.
    fn deliver(&mut self, cancel: &dyn Cancellation, outputs: &mut Outputs<'_>) -> Result<()> {
        let inputs = self.inputs;
        if let Some(outcome) = self.buffer.remove(&self.next) {
            let RenderedPage {
                rendering,
                context_bytes,
                cache,
                processing,
            } = outcome?;
            if let Some(cache) = cache {
                self.caches.push(cache);
            }
            self.buffered = self.buffered.saturating_sub(rendering.bytes.len() as u64);
            #[cfg(test)]
            collection_tests::COUNTS.with_borrow_mut(|n| n.contexts.push(context_bytes));
            #[cfg(not(test))]
            let _ = context_bytes;
            let route = inputs
                .routes
                .get(self.next)
                .ok_or_else(|| invalid("page outside the routes"))?;
            let bytes = deliverable(
                rendering,
                route.media_type == HTML,
                route,
                inputs.link_context,
                outputs.fragments,
                inputs.limits,
                cancel,
            )?;
            if let Some(processing) = processing {
                processing.collect(&route.destination, outputs.processing);
            }
            *outputs.produced += 1;
            account(
                outputs.output_bytes,
                *outputs.produced,
                bytes.len(),
                inputs.output_limits,
            )?;
            (outputs.deliver)(product(
                route.destination.clone(),
                bytes,
                &route.media_type,
                page_profile(&route.media_type)?,
            )?)?;
            self.next += 1;
        }
        Ok(())
    }

    /// The calling thread's part of one page, in route order: what a single
    /// thread does before it parses the page's data.
    fn prepare(
        &mut self,
        index: usize,
        route: &'r Route,
        cancel: &dyn Cancellation,
    ) -> Result<Job<'r>> {
        let inputs = self.inputs;
        let config = inputs.config;
        check(cancel)?;
        let page = *inputs
            .pages
            .get(&(route.language.as_str(), route.translation_id.as_str()))
            .ok_or_else(|| invalid("route has no authored page"))?;
        let (language_index, language) = config
            .languages
            .iter()
            .enumerate()
            .find(|(_, l)| l.code == page.language)
            .ok_or_else(|| invalid("undefined language"))?;
        if !inputs
            .names
            .get(page.template.as_str())
            .is_some_and(|r| r.kind == ResourceKind::Template)
        {
            return Err(Error::missing(format!(
                "undeclared site resource {}",
                page.template
            )));
        }
        let changed = self.cached_language != Some(route.language.as_str());
        let directory = super::url_directory(config, route);
        let urls_changed = self.cached_dir != Some(directory);
        let html = route.media_type == HTML;
        self.compile(html, cancel)?;
        if urls_changed {
            self.values.assets(super::AssetUrls::new(
                config,
                inputs.serving_base,
                inputs.placement,
                route,
            ))?;
            self.cached_dir = Some(directory);
        }
        if urls_changed || changed {
            self.cached_language = Some(route.language.as_str());
            self.navigation(route, page)?;
        }
        if changed {
            self.values.locale(
                language_index,
                &inputs
                    .documents
                    .get(language.data.as_str())
                    .ok_or_else(|| invalid("missing selected data"))?
                    .document,
                cancel,
            )?;
        }
        if urls_changed || changed {
            self.values.navigation(&self.navigation)?;
            self.snapshot = None;
        }
        let memory = self.share;
        let kept = inputs.documents.get(page.data.as_str());
        if !self.exclusive
            && self
                .values
                .shared_storage()
                .saturating_add(kept.map_or(0, |d| d.document.storage_bytes()))
                > self.lane_context_limit(html)
        {
            return Err(Error::invalid(
                "site_worker_share",
                "page context needs the ordered worker",
            ));
        }
        let members = members(inputs, route, (!self.exclusive).then_some(memory / 8))?;
        let snapshot = Arc::clone(
            self.snapshot
                .get_or_insert_with(|| Arc::new(self.values.clone())),
        );
        let data = self.page_data(page, cancel)?;
        Ok(Job {
            index,
            exclusive: self.exclusive,
            route,
            template: page.template.as_str(),
            html,
            values: snapshot,
            cache: self.caches.pop(),
            members,
            data,
        })
    }

    fn page_data(&self, page: &'r Page, cancel: &dyn Cancellation) -> Result<PageData<'r>> {
        if let Some(kept) = self.inputs.documents.get(page.data.as_str()) {
            return Ok(PageData::Kept(PageValue::new(
                kept.json.len(),
                &kept.document,
                cancel,
            )?));
        }
        let data = self
            .inputs
            .names
            .get(page.data.as_str())
            .copied()
            .ok_or_else(|| invalid("missing selected data"))?;
        Ok(PageData::Source {
            name: &page.data,
            bytes: data.bytes,
            format: DataFormat::of_resource(data)?,
        })
    }

    fn compile(&self, html: bool, cancel: &dyn Cancellation) -> Result<()> {
        let cell = self.shared.engine(self.exclusive, html);
        if cell.get().is_none() {
            let inputs = self.inputs;
            let policy = if html {
                inputs.policy
            } else {
                inputs.text_policy
            };
            let limits = if self.exclusive {
                inputs.limits
            } else {
                self.shared.slice
            };
            let compiled =
                template::compile(inputs.templates, policy, limits, cancel).map_err(|error| {
                    if self.exclusive
                        || error.disposition != regen_core::contracts::Disposition::LimitExceeded
                    {
                        error
                    } else {
                        Error::invalid(
                            "site_worker_share",
                            "template closure needs the ordered worker",
                        )
                    }
                })?;
            if cell.set(compiled).is_err() {
                return Err(invalid("page templates compiled twice"));
            }
        }
        Ok(())
    }

    /// The locale's navigation, as a single thread builds it.
    fn navigation(&mut self, route: &Route, page: &Page) -> Result<()> {
        let inputs = self.inputs;
        let config = inputs.config;
        self.navigation.clear();
        for target in inputs
            .localized
            .get(page.language.as_str())
            .ok_or_else(|| invalid("missing localized routes"))?
        {
            let target_page = inputs
                .pages
                .get(&(target.language.as_str(), target.translation_id.as_str()))
                .ok_or_else(|| invalid("missing navigation page"))?;
            let title = inputs
                .titles
                .get(target_page.data.as_str())
                .ok_or_else(|| invalid("missing navigation data"))?;
            self.navigation.push(serde_json::json!({"id":target.translation_id,"title":title,
                "media_type":target.media_type,"url":target.canonical,
                "path":routes::link(config,inputs.serving_base,&route.destination,&target.destination,&target.route)}));
        }
        Ok(())
    }
}

/// A page's own members, as a single thread builds them.
fn members<'r>(
    inputs: &Inputs<'r, '_>,
    route: &'r Route,
    budget: Option<u64>,
) -> Result<Members<'r>> {
    let config = inputs.config;
    let serving_base = inputs.serving_base;
    let mut charge = 0u64;
    let alternates = config
        .languages
        .iter()
        .zip(
            inputs
                .translations
                .get(route.translation_id.as_str())
                .ok_or_else(|| invalid("missing translation group"))?,
        )
        .map(|(language, target)| {
            let path = routes::link(config,serving_base,&route.destination,&target.destination,&target.route);
            charge = charge.saturating_add((1024 + path.len() + target.canonical.len() + language.code.len() + language.name.len() + language.direction.len()) as u64);
            if budget.is_some_and(|maximum| charge > maximum) {
                return Err(Error::invalid("site_worker_share", "alternate languages need the ordered worker"));
            }
            Ok(serde_json::json!({"code":language.code,"name":language.name,"direction":language.direction,"path":path,"url":target.canonical}))
        })
        .collect::<Result<Vec<_>>>()?;
    let current_path = routes::link(
        config,
        serving_base,
        &route.destination,
        &route.destination,
        &route.route,
    );
    Ok(Members {
        translation_id: &route.translation_id,
        canonical: &route.canonical,
        current_path,
        alternates,
    })
}

fn stopped_workers() -> Error {
    Error::new(
        regen_core::contracts::Disposition::ProviderError,
        "site_worker",
        "the page workers stopped before every page was rendered",
    )
}
