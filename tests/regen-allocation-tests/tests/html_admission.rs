// SPDX-License-Identifier: Apache-2.0
//! What the native HTML parses request from the allocator, counted by a global
//! allocator on the parsing thread, against what their admission charged. A
//! passing test describes these fixtures, not every page.
use regen_core::{
    NeverCancel,
    capacity::SiteCapacity,
    contracts::{Disposition, Limits},
};
use regen_render::html::{self, DomNode, NodeValue, ParsePolicy, Recovery};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

/// Counts the requested bytes (`Layout::size`) live on each thread and their
/// peak. Allocator metadata, alignment padding and RSS are not counted. The
/// default `realloc` allocates, copies and frees, so a reallocation holds both
/// buffers at its peak, as the admission assumes.
struct Counting;
thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}
fn add(bytes: usize) {
    let _ = LIVE.try_with(|live| {
        let now = live.get() + bytes as isize;
        live.set(now);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
    });
}
fn subtract(bytes: usize) {
    let _ = LIVE.try_with(|live| live.set(live.get() - bytes as isize));
}
#[expect(
    unsafe_code,
    reason = "J-TEST: measure the parser’s peak live allocations without changing its allocator semantics"
)]
// SAFETY: every call is forwarded unchanged to `System`; only counters change.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forward the caller’s valid layout to the system allocator.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            add(layout.size());
        }
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forward the caller’s valid layout to the system allocator.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            add(layout.size());
        }
        pointer
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: free the original system allocation with its original layout.
        unsafe { System.dealloc(pointer, layout) };
        subtract(layout.size());
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The most bytes `run` held at once on this thread above what it began with,
/// including the value it returns.
fn peak<T>(run: impl FnOnce() -> T) -> (u64, T) {
    let start = LIVE.with(Cell::get);
    PEAK.with(|peak| peak.set(start));
    let value = run();
    (
        u64::try_from(PEAK.with(Cell::get) - start).unwrap_or(0),
        value,
    )
}

#[test]
fn commonmark_reference_storage_fits_beside_the_source() {
    let text = "[manual]: /help?lang=en&amp;section=start \"Operator's guide\"\n";
    for source in [
        text.to_owned(),
        (0..32)
            .map(|i| text.replace("manual", &format!("part{i}")))
            .collect(),
    ] {
        for memory_bytes in [2048, 8192, 128 * 1024] {
            let limits = Limits {
                memory_bytes,
                ..Limits::bounded()
            };
            let (bytes, result) = peak(|| {
                regen_formats::check(
                    regen_formats::Profile::CommonMark,
                    source.as_bytes(),
                    &regen_formats::Context::default(),
                    &limits,
                    &NeverCancel,
                )
            });
            assert!(
                bytes + source.len() as u64 <= memory_bytes,
                "{} input + {bytes} peak allocated, {memory_bytes} allowed",
                source.len()
            );
            if memory_bytes == 128 * 1024 {
                assert!(result.is_ok());
            }
        }
    }
}

#[test]
fn commonmark_owned_strings_are_admitted_before_parsing() {
    for (source, memory_bytes) in [
        (
            format!("[r]: <{}&amp;>\n", "a".repeat(48 * 1024)),
            64 * 1024,
        ),
        (format!("~~~{}&amp;\n", "a".repeat(64 * 1024)), 192 * 1024),
        (
            format!("> x <a{}\n> >\n", "a".repeat(64 * 1024)),
            192 * 1024,
        ),
        (format!("`{}\nb`\n", "a".repeat(64 * 1024)), 192 * 1024),
    ] {
        #[cfg(debug_assertions)]
        let before = regen_formats::markdown::parser_constructions();
        let (allocated, result) = peak(|| {
            regen_formats::check(
                regen_formats::Profile::CommonMark,
                source.as_bytes(),
                &regen_formats::Context::default(),
                &Limits {
                    memory_bytes,
                    ..Limits::bounded()
                },
                &NeverCancel,
            )
        });
        #[cfg(debug_assertions)]
        assert_eq!(regen_formats::markdown::parser_constructions(), before);
        assert_eq!(
            result.as_ref().err().map(|e| e.message.as_str()),
            Some("CommonMark parser tree")
        );
        assert!(allocated + source.len() as u64 <= memory_bytes);
    }
}

/// Compare the DB budget with the pinned standard library's actual B-tree
/// allocations (including internal nodes), not with a second copy of its formula.
#[test]
fn object_budget_covers_measured_tree_allocations() {
    use regen_db::json::Json;
    for count in [1, 11, 12, 128, 1024] {
        let (held, object) = peak(|| {
            let mut entries = std::collections::BTreeMap::new();
            for i in 0..count {
                entries.insert(i.to_string(), Json::Null);
            }
            Json::Object(entries)
        });
        assert!(
            object.memory_bytes() >= held + size_of::<Json>() as u64,
            "{count} entries: {held} heap bytes"
        );
    }
}

/// `head`, then `unit(i)` until `target` bytes, then `tail`.
fn page(head: &str, unit: impl Fn(usize) -> String, tail: &str, target: usize) -> Vec<u8> {
    let mut out = String::from(head);
    let mut index = 0;
    while out.len() + tail.len() < target {
        out.push_str(&unit(index));
        index += 1;
    }
    out.push_str(tail);
    out.into_bytes()
}
const DOC: &str = "<!doctype html><html lang=en><head><title>t</title></head><body>";

/// A ledger page shaped like ReGen's graph and guide pages: list items with
/// anchors, headings, disclosures and definition lists.
fn ledger(target: usize) -> Vec<u8> {
    page(
        DOC,
        |i| {
            format!(
                "<li id=\"node-{i:x}\"><h4>Occurrence {i} label</h4><p><strong>Occurrence o{i}</strong> \u{2014} available</p>\
                 <details><summary>Exact artifact metadata</summary><dl><dt>Artifact ID</dt><dd>artifact-{i}</dd>\
                 <dt>Bytes / SHA-256</dt><dd>{i} / 6c6049c7e40aaa41e3041c261b7a24ff00b8d9779169f006fc797ce2ec4b1c71</dd></dl></details>\
                 <a href=\"#node-{:x}\">o{}</a></li>",
                i + 1,
                i + 1
            )
        },
        "</body></html>",
        target,
    )
}

/// Ordinary and adversarial shapes, each about `target` bytes.
fn shapes(target: usize) -> Vec<(&'static str, Vec<u8>)> {
    let formatting: String = (0..58).map(|i| format!("<b id=f{i}>")).collect();
    vec![
        ("ledger", ledger(target)),
        ("text", page(DOC, |_| "word ".into(), "", target)),
        (
            "text-lines",
            page(&format!("{DOC}<p>"), |_| "x\n".into(), "", target),
        ),
        (
            "comment",
            page(&format!("{DOC}<!--"), |_| "comment ".into(), "-->", target),
        ),
        (
            "attribute-value",
            page(
                &format!("{DOC}<p title=\""),
                |_| "value ".into(),
                "\">x",
                target,
            ),
        ),
        (
            "raw-text-nul",
            page(&format!("{DOC}<textarea>"), |_| "\0".into(), "", target),
        ),
        (
            "character-references",
            page(&format!("{DOC}<p>"), |_| "&amp;".into(), "", target),
        ),
        ("tiny-paragraphs", page(DOC, |_| "<p>".into(), "", target)),
        ("tiny-breaks", page(DOC, |_| "<br>".into(), "", target)),
        ("tiny-pairs", page(DOC, |_| "<i></i>".into(), "", target)),
        (
            "tiny-text-pairs",
            page(DOC, |_| "<i>x</i>".into(), "", target),
        ),
        ("comments", page(DOC, |_| "<!---->".into(), "", target)),
        (
            "attributes-one-tag",
            page(&format!("{DOC}<p"), |i| format!(" a{i:x}"), ">x", target),
        ),
        (
            "attributes-valued",
            page(&format!("{DOC}<p"), |i| format!(" a{i:x}=v"), ">x", target),
        ),
        (
            "attributes-many-tags",
            page(DOC, |_| "<i a b c d e f g h></i>".into(), "", target),
        ),
        (
            "deep",
            page(
                DOC,
                |_| format!("{}x{}", "<div>".repeat(60), "</div>".repeat(60)),
                "",
                target,
            ),
        ),
        (
            "misnested-formatting",
            page(
                &format!("{DOC}<p>{formatting}</p>"),
                |_| "<div>x</div>".into(),
                "",
                target,
            ),
        ),
        (
            "table-text",
            page(&format!("{DOC}<table>"), |_| "x\n".into(), "", target),
        ),
        (
            "script-less-than",
            page(&format!("{DOC}<script>"), |_| "<x".into(), "", target),
        ),
        (
            "svg-paths",
            page(
                &format!("{DOC}<svg>"),
                |i| format!("<path d=\"M{i} 0\" xlink:href=\"#a\"/>"),
                "",
                target,
            ),
        ),
        (
            "templates",
            page(DOC, |_| "<template><p>x</p></template>".into(), "", target),
        ),
        (
            "selected-content",
            page(
                &format!("{DOC}<select><button><selectedcontent></selectedcontent></button>"),
                |i| format!("<option>{i}</option>"),
                "</select>",
                target.min(16 * 1024),
            ),
        ),
        (
            "links",
            page(DOC, |i| format!("<a href=\"#n{i}\">n{i}</a> "), "", target),
        ),
    ]
}

fn recovery() -> ParsePolicy {
    ParsePolicy::document_recovery()
}

/// Neither parse holds more than it charged; a refused parse never held more
/// than the selected `memory_bytes`.
fn check_held(name: &str, bytes: &[u8], limits: &Limits) {
    let (held, parsed) = peak(|| html::parse(bytes, "shape", &recovery(), limits, &NeverCancel));
    match parsed {
        Ok(document) => assert!(
            held <= document.accounted_bytes() && document.accounted_bytes() <= limits.memory_bytes,
            "{name}: observed parse held {held}, charged {}",
            document.accounted_bytes()
        ),
        Err(error) => {
            assert_eq!(
                error.disposition,
                Disposition::LimitExceeded,
                "{name}: {error:?}"
            );
            assert!(
                held <= limits.memory_bytes,
                "{name}: refused observed parse held {held}"
            );
        }
    }
    let (held, validity) =
        peak(|| html::validate(bytes, "shape", &recovery(), limits, &NeverCancel));
    match validity {
        Ok(validity) => assert!(
            held <= validity.accounted_bytes() && validity.accounted_bytes() <= limits.memory_bytes,
            "{name}: validity parse held {held}, charged {}",
            validity.accounted_bytes()
        ),
        Err(error) => {
            assert_eq!(
                error.disposition,
                Disposition::LimitExceeded,
                "{name}: {error:?}"
            );
            assert!(
                held <= limits.memory_bytes,
                "{name}: refused validity parse held {held}"
            );
        }
    }
}

#[test]
fn every_shape_holds_no_more_than_its_parse_charged() {
    let limits = SiteCapacity::LargeV1.limits();
    for (name, bytes) in shapes(64 * 1024) {
        check_held(name, &bytes, &limits);
    }
}

#[test]
fn every_budget_bounds_what_a_parse_holds_before_it_refuses() {
    for (name, bytes) in shapes(16 * 1024) {
        for memory_bytes in [16 << 10, 64 << 10, 256 << 10, 1 << 20, 4 << 20, 16 << 20] {
            let mut limits = Limits::bounded();
            limits.memory_bytes = memory_bytes;
            check_held(name, &bytes, &limits);
        }
    }
}

#[test]
fn a_page_the_single_factor_refused_is_admitted_and_dense_or_huge_pages_still_refuse() {
    // A ledger page in a budget of 256 bytes a byte: the old reservation of 512
    // bytes a byte (plus 4096) refused it before parsing; both parses admit it.
    let ledger = ledger(1 << 20);
    let mut limits = Limits::bounded();
    limits.memory_bytes = 256 * ledger.len() as u64;
    assert!(512 * ledger.len() as u64 + 4096 > limits.memory_bytes);
    let strict = ParsePolicy {
        recovery: Recovery::Strict,
        fragment: None,
        scripting: false,
    };
    let document = html::parse(&ledger, "ledger", &strict, &limits, &NeverCancel).unwrap();
    assert!(document.accounted_bytes() <= limits.memory_bytes);
    html::validate(&ledger, "ledger", &strict, &limits, &NeverCancel).unwrap();

    // Two MiB of nothing but paragraphs: each parse charges more than the
    // bounded capacity holds and refuses while parsing, never above it.
    let dense = page(DOC, |_| "<p>".into(), "", 2 << 20);
    check_held("dense", &dense, &Limits::bounded());
    assert!(
        html::parse(
            &dense,
            "dense",
            &recovery(),
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
    assert!(
        html::validate(
            &dense,
            "dense",
            &recovery(),
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );

    // A page whose input-proportional reservation alone exceeds the bounded
    // capacity is refused before the tokenizer starts, naming the capacity
    // that admits the reservation.
    let huge = page(DOC, |_| "word ".into(), "", 13 << 20);
    for refused in [
        html::parse(&huge, "huge", &recovery(), &Limits::bounded(), &NeverCancel).map(|_| ()),
        html::validate(&huge, "huge", &recovery(), &Limits::bounded(), &NeverCancel).map(|_| ()),
    ] {
        let error = refused.unwrap_err();
        assert_eq!(error.disposition, Disposition::LimitExceeded);
        assert!(
            error.message.contains("--capacity large"),
            "{}",
            error.message
        );
    }
    html::validate(
        &huge,
        "huge",
        &recovery(),
        &SiteCapacity::LargeV1.limits(),
        &NeverCancel,
    )
    .unwrap();
}

#[test]
fn the_validity_parse_reaches_the_same_verdict_as_the_observed_parse() {
    let strict = ParsePolicy {
        recovery: Recovery::Strict,
        fragment: None,
        scripting: false,
    };
    let limits = SiteCapacity::LargeV1.limits();
    for (name, bytes) in shapes(4 * 1024) {
        let observed = html::parse(&bytes, "shape", &recovery(), &limits, &NeverCancel);
        let validity = html::validate(&bytes, "shape", &recovery(), &limits, &NeverCancel);
        // More than `diagnostics` parse errors refuse both (misnested formatting, NUL in text).
        let (Ok(observed), Ok(validity)) = (observed, validity) else {
            assert_eq!(
                html::parse(&bytes, "shape", &recovery(), &limits, &NeverCancel)
                    .map(|_| ())
                    .unwrap_err()
                    .message,
                "HTML diagnostics",
                "{name}"
            );
            assert_eq!(
                html::validate(&bytes, "shape", &recovery(), &limits, &NeverCancel)
                    .map(|_| ())
                    .unwrap_err()
                    .message,
                "HTML diagnostics",
                "{name}"
            );
            continue;
        };
        assert_eq!(validity.recovered_input, observed.recovered_input, "{name}");
        assert_eq!(validity.quirks, observed.quirks, "{name}");
        assert_eq!(
            validity.diagnostics.len(),
            observed.diagnostics.len(),
            "{name}"
        );
        assert_eq!(
            html::validate(&bytes, "shape", &strict, &limits, &NeverCancel).is_ok(),
            html::parse(&bytes, "shape", &strict, &limits, &NeverCancel).is_ok(),
            "{name}"
        );
    }
}

#[derive(Debug, Default)]
struct Measured {
    bytes: usize,
    held: u64,
    accounted: u64,
    validity_held: u64,
    validity_accounted: u64,
    refused: Option<String>,
    validity_refused: Option<String>,
    tokens: usize,
    attributes: usize,
    transitions: usize,
    nodes: usize,
}
fn nodes(node: &DomNode) -> usize {
    1 + node.children.iter().map(nodes).sum::<usize>() + node.template.as_deref().map_or(0, nodes)
}
fn measure(bytes: &[u8], limits: &Limits) -> Measured {
    let (held, parsed) = peak(|| html::parse(bytes, "measured", &recovery(), limits, &NeverCancel));
    let (validity_held, validity) =
        peak(|| html::validate(bytes, "measured", &recovery(), limits, &NeverCancel));
    let mut measured = Measured {
        bytes: bytes.len(),
        held,
        validity_held,
        ..Measured::default()
    };
    match validity {
        Ok(validity) => measured.validity_accounted = validity.accounted_bytes(),
        Err(error) => {
            measured.validity_refused = Some(format!("{}: {}", error.code, error.message))
        }
    }
    match parsed {
        Ok(document) => {
            measured.accounted = document.accounted_bytes();
            measured.tokens = document.tokens.len();
            measured.attributes = document.attributes.len();
            measured.transitions = document.transitions.len();
            measured.nodes = nodes(document.tree());
            if let NodeValue::Document = document.tree().value {}
        }
        Err(error) => measured.refused = Some(format!("{}: {}", error.code, error.message)),
    }
    measured
}
fn report(name: &str, measured: &Measured) {
    let per_byte = |value: u64| value as f64 / measured.bytes.max(1) as f64;
    println!(
        "{name:<34} bytes={:>9} observed: held/byte={:>7.1} charged/byte={:>7.1} validity: held/byte={:>6.1} charged/byte={:>6.1} tokens={:>7} attributes={:>7} transitions={:>8} nodes={:>8} {} / {}",
        measured.bytes,
        per_byte(measured.held),
        per_byte(measured.accounted),
        per_byte(measured.validity_held),
        per_byte(measured.validity_accounted),
        measured.tokens,
        measured.attributes,
        measured.transitions,
        measured.nodes,
        measured.refused.as_deref().unwrap_or("parsed"),
        measured.validity_refused.as_deref().unwrap_or("valid"),
    );
}

#[test]
#[ignore = "measurement: run with --ignored --nocapture"]
fn measured_shapes() {
    let limits = SiteCapacity::LargeV1.limits();
    for target in [64 * 1024, 512 * 1024] {
        for (name, bytes) in shapes(target) {
            report(name, &measure(&bytes, &limits));
        }
    }
}

/// `REGEN_HTML_CORPUS=DIR`: every `*.html` file of DIR, measured under the
/// large capacity, and with the graph feature the full page of every
/// `*.graph.json` graph.
#[test]
#[ignore = "measurement: run with --ignored --nocapture and REGEN_HTML_CORPUS"]
fn measured_corpus() {
    let Some(directory) = std::env::var_os("REGEN_HTML_CORPUS") else {
        return;
    };
    let limits = SiteCapacity::LargeV1.limits();
    let mut entries: Vec<_> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(&path).unwrap();
        if name.ends_with(".html") {
            report(&name, &measure(&bytes, &limits));
        }
        #[cfg(feature = "graph")]
        if name.ends_with(".graph.json") {
            report(&name, &measure(&graph_page(&bytes, &limits), &limits));
        }
    }
}

#[cfg(feature = "graph")]
fn graph_page(source: &[u8], limits: &Limits) -> Vec<u8> {
    use regen_core::{ArtifactStorage, BindingStorage};
    use regen_render::graph;
    let config = serde_json::to_vec(&serde_json::json!({"format":"regen.graph-config/1",
        "bounds":regen_core::graph::Bounds::selected(limits),"selected":[],"path":null}))
    .unwrap();
    let configuration = ArtifactStorage::capture(
        "graph-config",
        "configuration",
        "application/json",
        BindingStorage::new(
            graph::CONFIG_ID,
            "1.0.0",
            regen_core::sha256(graph::CONFIG_SCHEMA),
        )
        .unwrap(),
        &config,
    )
    .unwrap();
    let artifact = ArtifactStorage::capture(
        "graph-source",
        "graph-source",
        "application/json",
        graph::data_profile().unwrap(),
        source,
    )
    .unwrap();
    let rendered = graph::render(
        &configuration,
        &config,
        &artifact,
        source,
        limits,
        &NeverCancel,
    )
    .unwrap();
    rendered
        .products
        .into_iter()
        .find(|product| product.destination == "index.html")
        .unwrap()
        .bytes
}
