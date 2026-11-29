// SPDX-License-Identifier: Apache-2.0
#![no_main]
#[path = "../html_sink.rs"]
mod html_sink;
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_render::html::{self, DomNode, Fragment, ParsePolicy};
use std::sync::{
    Once,
    atomic::{AtomicU64, Ordering},
};

static COMPARISONS: AtomicU64 = AtomicU64::new(0);
static REGISTER_COMPARISON_REPORT: Once = Once::new();

unsafe extern "C" {
    fn atexit(callback: extern "C" fn()) -> i32;
}

fn write_comparison_count(count: u64) {
    let Some(directory) = std::env::var_os("REGEN_HTML_COMPARISON_COUNTS") else {
        return;
    };
    let path = std::path::PathBuf::from(directory).join(format!("{}.count", std::process::id()));
    std::fs::write(path, count.to_string()).expect("write HTML comparison count");
}

extern "C" fn write_final_comparison_count() {
    write_comparison_count(COMPARISONS.load(Ordering::Relaxed));
}

fn record_comparison() {
    REGISTER_COMPARISON_REPORT.call_once(|| {
        // SAFETY: the callback has C linkage, captures no state and remains
        // valid for the process lifetime.
        assert_eq!(unsafe { atexit(write_final_comparison_count) }, 0);
    });
    let count = COMPARISONS.fetch_add(1, Ordering::Relaxed) + 1;
    // Keep bounded progress when the runtime exits without normal shutdown.
    if count == 1 || count.is_multiple_of(4096) {
        write_comparison_count(count);
    }
}

fn assert_reader_error(error: &regen_core::Error) {
    assert!(
        matches!(
            error.disposition,
            Disposition::InvalidInput | Disposition::LimitExceeded
        ),
        "{error}"
    );
    assert_ne!(error.message, "HTML DOM depth");
    assert_ne!(error.message, "HTML fragment DOM depth");
}

fn check_tree(
    node: &DomNode,
    document: bool,
    depth: u64,
    maximum: &mut u64,
    starts: &mut Vec<(usize, usize)>,
) {
    *maximum = (*maximum).max(depth);
    assert_eq!(
        matches!(node.value, html::NodeValue::Document),
        document,
        "documents occur only at the root and as template contents"
    );
    if node.origin == "source_start_tag" {
        let span = node.source.as_ref().expect("source start-tag span");
        starts.push((span.start, span.end));
    }
    for child in &node.children {
        check_tree(child, false, depth + 1, maximum, starts);
    }
    if let Some(template) = &node.template {
        check_tree(template, true, depth + 1, maximum, starts);
    }
}

fn check_observed(document: &html::HtmlDocument<'_>, bytes: &[u8], limits: &Limits) {
    let mut starts = Vec::new();
    let mut maximum = 0;
    check_tree(document.tree(), true, 0, &mut maximum, &mut starts);
    assert!(maximum <= limits.depth);
    starts.sort_unstable();
    let tokens: Vec<_> = document
        .tokens
        .iter()
        .filter(|token| token.kind == "start_tag")
        .map(|token| (token.span.start, token.span.end))
        .collect();
    let mut next = 0;
    for span in starts {
        let Some(found) = tokens[next..].iter().position(|token| *token == span) else {
            panic!("element source span is not a start-tag token span");
        };
        next += found + 1;
    }
    for span in document
        .tokens
        .iter()
        .map(|token| &token.span)
        .chain(document.attributes.iter().map(|attribute| &attribute.span))
        .chain(
            document
                .diagnostics
                .iter()
                .map(|diagnostic| &diagnostic.observed_interval),
        )
    {
        assert!(bytes.get(span.start..span.end).is_some());
    }
    assert!(
        document
            .transitions
            .iter()
            .all(|transition| transition.offset <= bytes.len())
    );
}

regen_fuzz::target!(|input: &[u8]| {
    let Some((header, bytes)) = input.split_at_checked(4) else {
        return;
    };
    let fragment = (header[0] & 1 != 0).then(|| Fragment {
        namespace: "http://www.w3.org/1999/xhtml".into(),
        local: "body".into(),
        attributes: Vec::new(),
        scripting: false,
        form_ancestor: false,
    });
    let policy = ParsePolicy {
        fragment,
        ..ParsePolicy::document_recovery()
    };

    if header[0] & 0x80 == 0 {
        let mut limits = Limits::bounded();
        limits.diagnostics = 1 + u64::from(header[0] % 16);
        limits.depth = 2 + u64::from(header[1] % 15);
        limits.units = 16 + u64::from(header[2]);
        limits.memory_bytes = 32_768 + u64::from(header[3]) * 1_024;
        let observed = html::parse(bytes, "input", &policy, &limits, &NeverCancel);
        let validity = html::validate(bytes, "input", &policy, &limits, &NeverCancel);
        let identifiers =
            html::fragment_identifiers(bytes, "input", &policy, &limits, &NeverCancel);
        if let Err(error) = &observed {
            assert_reader_error(error);
        }
        if let Err(error) = &validity {
            assert_reader_error(error);
        }
        if let Err(error) = &identifiers {
            assert_reader_error(error);
        }
        if let Ok(document) = observed {
            check_observed(&document, bytes, &limits);
        }
        return;
    }

    // Entry agreement is checked at bounded limits with varied depth.
    let mut selected = Limits::bounded();
    selected.depth = 2 + u64::from(header[1] % 15);
    let observed = html::parse(bytes, "input", &policy, &selected, &NeverCancel);
    let validity = html::validate(bytes, "input", &policy, &selected, &NeverCancel);
    let identifiers = html::fragment_identifiers(bytes, "input", &policy, &selected, &NeverCancel);
    assert_eq!(observed.is_ok(), validity.is_ok());
    assert_eq!(observed.is_ok(), identifiers.is_ok());
    if let Err(error) = &observed {
        assert_reader_error(error);
    }
    if let Err(error) = &validity {
        assert_reader_error(error);
    }
    if let Err(error) = &identifiers {
        assert_reader_error(error);
    }
    if let (Ok(document), Ok(_), Ok(identifiers)) = (observed, validity, identifiers) {
        check_observed(&document, bytes, &selected);
        // The plain sink differentially checks product limits and charging. The
        // html5lib corpus is the tree-construction oracle.
        let product = html_sink::assert_same(bytes, &policy, document.tree());
        assert!(product.maximum_depth <= selected.depth);
        assert_eq!(product.identifiers, identifiers.identifiers);
        record_comparison();
    }
});
