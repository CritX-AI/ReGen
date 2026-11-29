// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "html")]
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_render::html::{
    self, DomNode, Fragment, NodeValue, ParsePolicy, Recovery,
    inert::{self, LossKind, Policy, Representation, SourceExtent},
};
use std::{cell::Cell, mem::size_of_val};

fn parse(source: &[u8]) -> html::HtmlDocument<'_> {
    html::parse(
        source,
        "inert-original",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap()
}
fn render<'document>(document: &'document html::HtmlDocument<'_>) -> inert::Rendered<'document> {
    inert::render(
        document,
        &Policy::TextOnlyV1,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap()
}
type Element<'a> = (&'a str, &'a [(String, String, String)]);
fn elements<'a>(node: &'a DomNode, result: &mut Vec<Element<'a>>) {
    if let NodeValue::Element {
        namespace,
        local,
        attributes,
    } = &node.value
    {
        assert_eq!(namespace, "http://www.w3.org/1999/xhtml");
        assert!(
            matches!(
                local.as_str(),
                "html"
                    | "head"
                    | "body"
                    | "br"
                    | "p"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "ul"
                    | "ol"
                    | "li"
                    | "dl"
                    | "dt"
                    | "dd"
                    | "blockquote"
                    | "pre"
                    | "code"
                    | "em"
                    | "strong"
                    | "b"
                    | "i"
                    | "s"
                    | "u"
                    | "small"
                    | "sub"
                    | "sup"
                    | "div"
                    | "span"
                    | "table"
                    | "caption"
                    | "colgroup"
                    | "col"
                    | "thead"
                    | "tbody"
                    | "tfoot"
                    | "tr"
                    | "td"
                    | "th"
            ),
            "active/unsupported output element: {local}"
        );
        for (ns, key, value) in attributes {
            assert!(ns.is_empty());
            match key.as_str() {
                "title" | "alt" => assert!(value.len() <= 512),
                "colspan" | "rowspan" => {
                    assert!(matches!(local.as_str(), "td" | "th"));
                    assert!((1..=1000).contains(&value.parse::<usize>().unwrap()));
                }
                "span" => {
                    assert!(matches!(local.as_str(), "col" | "colgroup"));
                    assert!((1..=1000).contains(&value.parse::<usize>().unwrap()));
                }
                _ => panic!("forbidden output attribute: {key}"),
            }
        }
        result.push((local, attributes));
    }
    assert!(node.template.is_none());
    for child in &node.children {
        elements(child, result);
    }
}
fn assert_inert(bytes: &[u8]) {
    let document = parse(bytes);
    elements(document.tree(), &mut Vec::new());
}
fn text(node: &DomNode, output: &mut String) {
    if let NodeValue::Text { text } = &node.value {
        output.push_str(text);
    }
    for child in &node.children {
        text(child, output);
    }
}

#[test]
fn malicious_network_active_template_and_foreign_content_become_only_text() {
    let source = br#"<!doctype html><html manifest='https://bad.invalid/app'><head>
      <base href='https://bad.invalid/'><meta http-equiv='refresh' content='0;url=https://bad.invalid'>
      <link rel='stylesheet' href='https://bad.invalid/css'><style>@import 'https://bad.invalid/import';</style>
      <script>parent.postMessage('authority','*');location='https://bad.invalid/script'</script></head><body onload='alert(1)'>
      <p title='ordinary' onclick='alert(1)' style='background:url(https://bad.invalid/style)' id='clobber' class='overlay'>read me</p>
      <form action='https://bad.invalid/form'><input autofocus formaction='https://bad.invalid/submit'><button>submit</button></form>
      <object data='https://bad.invalid/object'><embed src='https://bad.invalid/embed'></object>
      <iframe srcdoc='&lt;script&gt;alert(1)&lt;/script&gt;' src='https://bad.invalid/frame'></iframe>
      <img src='data:image/svg+xml,bad' srcset='https://bad.invalid/raster 1x' onerror='alert(1)'>
      <template><p title='inside'>template body</p><script>alert('template')</script></template>
      <svg><foreignObject><p onclick='alert(1)'>foreign HTML</p></foreignObject><a xlink:href='javascript:alert(1)'>svg</a></svg>
      <math><annotation-xml encoding='text/html'><p>math HTML</p></annotation-xml></math>
      <a href='javascript:alert(1)' ping='https://bad.invalid/ping' target='_top'>go</a>
      </body></html>"#;
    let document = parse(source);
    let output = render(&document);
    assert_ne!(output.bytes(), document.serialize());
    assert_inert(output.bytes());
    let escaped = std::str::from_utf8(output.bytes()).unwrap();
    assert!(escaped.contains("&lt;script&gt;parent.postMessage"));
    assert!(escaped.contains("&lt;template&gt;"));
    assert!(escaped.contains("&lt;foreignObject&gt;"));
    assert!(escaped.contains("&lt;p onclick=&quot;alert(1)&quot;&gt;foreign HTML&lt;/p&gt;"));
    assert!(escaped.contains("data:image/svg+xml,bad")); // Displayed, not an image source.
    assert!(escaped.contains("<p title=\"ordinary\">read me</p>"));
    assert!(
        output
            .losses()
            .iter()
            .any(|l| l.kind == LossKind::ForeignSubtreeExplained)
    );
    assert!(
        output
            .losses()
            .iter()
            .any(|l| l.kind == LossKind::AttributeRemoved)
    );
    assert_eq!(document.serialize(), source);
}

#[test]
fn parser_recovery_and_mutation_xss_shapes_cannot_escape_the_allowlist() {
    for source in [
        "<svg><style><a title='</style><img src=x onerror=alert(1)>'>",
        "<math><mtext><table><mglyph><style><!--</style><img title='--><img src=x onerror=alert(1)>'>",
        "<table><form><input name=x><tr><td><svg><foreignObject><template><script>x</script></template></foreignObject></svg>",
        "<noscript><p title='</noscript><img src=x onerror=alert(1)>'>fallback</p></noscript>",
        "<!doctype html><frameset><frame src='https://bad.invalid/frame'></frameset>",
        "<select><button><selectedcontent></selectedcontent></button><option><script>alert(1)</script>choice</select>",
        "<!--><script>alert(1)</script>--><p a=1 a=2>duplicate",
        "<plaintext><img src=x onerror=alert(1)>",
    ] {
        let document = parse(source.as_bytes());
        let output = render(&document);
        assert_inert(output.bytes());
        assert!(output.losses().iter().any(|l| matches!(
            l.kind,
            LossKind::SubtreeExplained | LossKind::ForeignSubtreeExplained
        )));
        if document.recovered_input {
            assert!(output.native_diagnostic_count() > 0);
            assert!(
                output
                    .losses()
                    .iter()
                    .any(|l| l.kind == LossKind::NativeParseRecovery)
            );
        }
    }
}

#[test]
fn allowlisted_structure_text_entities_and_pre_newlines_survive_native_reparse() {
    let source = b"<!doctype html><h2>Title</h2><p>A&amp;B &lt;tag&gt; \"quoted\" 'apostrophe'<br><em>em</em><strong>strong</strong></p><ul><li>one<li>two</ul><dl><dt>term<dd>definition</dl><blockquote><pre>\n\n  raw &lt;x&gt;\n</pre><code>code</code></blockquote><table><caption>caption</caption><colgroup><col span=2></colgroup><thead><tr><th colspan=2>head</thead><tbody><tr><td rowspan=2>a<td>b</tbody><tfoot><tr><td>foot</table>";
    let document = parse(source);
    let output = render(&document);
    let reparsed = parse(output.bytes());
    assert_inert(output.bytes());
    let mut original_text = String::new();
    let mut rendered_text = String::new();
    text(document.tree(), &mut original_text);
    text(reparsed.tree(), &mut rendered_text);
    assert_eq!(original_text, rendered_text);
    let mut original_elements = Vec::new();
    let mut output_elements = Vec::new();
    elements(document.tree(), &mut original_elements);
    elements(reparsed.tree(), &mut output_elements);
    assert_eq!(original_elements, output_elements);
    assert_eq!(document.serialize(), source);
}

#[test]
fn only_bounded_text_and_table_counts_are_attributes_not_markup() {
    let exact = "é".repeat(256); // UTF-8 byte ceiling, not scalar count.
    let source = format!(
        "<p title='&quot;&gt;&lt;img src=x onerror=alert(1)&gt;' alt='{exact}' style='x' onclick='x' data-x='x' xmlns='x'>A&amp;B</p><span title='{exact}x'>long</span><table><colgroup span='1000'><col span='0'></colgroup><tr><td colspan='1' rowspan='1000'>ok<td colspan='1001' rowspan='0'>bad<td colspan='+2' rowspan=' 2 '>syntax<td colspan='0002'>digits</table>"
    );
    let document = parse(source.as_bytes());
    let output = render(&document);
    assert_inert(output.bytes());
    let reparsed = parse(output.bytes());
    let mut nodes = Vec::new();
    elements(reparsed.tree(), &mut nodes);
    let p = nodes.iter().find(|(name, _)| *name == "p").unwrap();
    assert_eq!(p.1.len(), 2);
    assert_eq!(p.1[0].2, "\"><img src=x onerror=alert(1)>");
    assert_eq!(p.1[1].2, exact);
    let span = nodes.iter().find(|(name, _)| *name == "span").unwrap();
    assert!(span.1.is_empty());
    let cells: Vec<_> = nodes.iter().filter(|(name, _)| *name == "td").collect();
    assert_eq!(cells[0].1.len(), 2);
    assert!(cells[1].1.is_empty());
    assert!(cells[2].1.is_empty());
    assert_eq!(cells[3].1[0].2, "0002");
    assert!(
        output
            .losses()
            .iter()
            .filter(|l| l.kind == LossKind::AttributeValueRejected)
            .count()
            >= 6
    );
}

#[test]
fn native_source_binding_and_snapshot_custody_cannot_be_relabelled() {
    let source = b"<p>A&amp;B</p><p>A&amp;B</p>";
    let mut document = parse(source);
    let expected = render(&document).bytes().to_vec();
    let mut detached = document.tree().clone();
    detached.children.clear();
    document.tokens.clear();
    document.attributes.clear();
    document.transitions.clear();
    document.diagnostics.clear();
    document.implementation = "caller-claimed-parser";
    document.recovered_input = false;
    let output = render(&document);
    assert_eq!(output.bytes(), expected);
    assert_eq!(output.source().artifact_id, "inert-original");
    assert_eq!(output.source().sha256, regen_core::sha256(source));
    assert_eq!(
        (output.source().start, output.source().end),
        (0, source.len())
    );
    assert_eq!(output.policy_binding(), inert::POLICY_BINDING);
    assert_eq!(output.policy_bytes(), inert::POLICY_BYTES);
    assert_eq!(output.media_type(), "text/html");
    assert!(output.native_diagnostic_count() > 0); // Missing doctype is retained privately.
    let mut p_tokens = Vec::new();
    for (ordinal, provenance) in output.provenance().iter().enumerate() {
        assert_eq!(provenance.node, ordinal);
        assert!(provenance.output.start <= provenance.output.end);
        assert!(provenance.output.end <= output.bytes().len());
        if provenance.representation == Representation::EscapedText {
            assert_eq!(provenance.source, SourceExtent::WholeDocument);
        }
        if provenance.native_origin == "source_start_tag"
            && provenance.representation == Representation::AllowedElement
            && let SourceExtent::NativeToken { start, end } = provenance.source
        {
            p_tokens.push((start, end));
        }
    }
    assert_eq!(p_tokens, [(0, 3), (14, 17)]);
    assert!(
        output
            .losses()
            .iter()
            .all(|loss| loss.node < output.provenance().len())
    );
    let wire = serde_json::to_value(&document).unwrap();
    assert!(wire.get("tree").is_some());
    assert!(wire.get("native_source").is_none());
    assert_eq!(document.serialize(), source);
    drop(output);
    let allocation = document.tree().children.as_ptr();
    let transferred = document.into_tree();
    assert_eq!(transferred.children.as_ptr(), allocation);
    assert!(!transferred.children.is_empty());
}

#[test]
fn fragment_and_scripting_modes_are_explicit_errors_but_strict_document_is_supported() {
    for policy in [
        ParsePolicy {
            scripting: true,
            ..ParsePolicy::document_recovery()
        },
        ParsePolicy {
            fragment: Some(Fragment {
                namespace: "http://www.w3.org/1999/xhtml".into(),
                local: "div".into(),
                attributes: Vec::new(),
                scripting: false,
                form_ancestor: false,
            }),
            ..ParsePolicy::document_recovery()
        },
        ParsePolicy {
            fragment: Some(Fragment {
                namespace: "http://www.w3.org/2000/svg".into(),
                local: "svg".into(),
                attributes: Vec::new(),
                scripting: false,
                form_ancestor: false,
            }),
            ..ParsePolicy::document_recovery()
        },
    ] {
        let document = html::parse(
            b"<p>text</p>",
            "mode",
            &policy,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(
            inert::render(
                &document,
                &Policy::TextOnlyV1,
                &Limits::bounded(),
                &NeverCancel
            )
            .unwrap_err()
            .code,
            "inert_parse_mode"
        );
    }
    let strict = ParsePolicy {
        recovery: Recovery::Strict,
        fragment: None,
        scripting: false,
    };
    let document = html::parse(
        b"<!doctype html><html><head></head><body><p>text</p></body></html>",
        "strict-document",
        &strict,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let output = render(&document);
    assert_eq!(output.bytes(), b"<p>text</p>");
    assert_eq!(output.native_diagnostic_count(), 0);
}

#[test]
fn complete_output_metadata_and_traversal_limits_fail_without_truncated_success() {
    let source = format!(
        "<p title='ok'>{}</p><script>{}</script>",
        "&amp;".repeat(600),
        "&<>\"'".repeat(100)
    );
    let document = parse(source.as_bytes());
    let output = render(&document);
    let mut limits = Limits::bounded();
    limits.output_bytes = output.bytes().len() as u64;
    assert_eq!(
        inert::render(&document, &Policy::TextOnlyV1, &limits, &NeverCancel)
            .unwrap()
            .bytes(),
        output.bytes()
    );
    limits.output_bytes -= 1;
    assert_eq!(
        inert::render(&document, &Policy::TextOnlyV1, &limits, &NeverCancel)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    let metadata = size_of_val(output.provenance()) + size_of_val(output.losses());
    limits = Limits::bounded();
    limits.report_bytes = metadata as u64;
    assert!(inert::render(&document, &Policy::TextOnlyV1, &limits, &NeverCancel).is_ok());
    limits.report_bytes -= 1;
    assert_eq!(
        inert::render(&document, &Policy::TextOnlyV1, &limits, &NeverCancel)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    limits = Limits::bounded();
    limits.diagnostics = output.losses().len() as u64;
    assert_eq!(
        inert::render(&document, &Policy::TextOnlyV1, &limits, &NeverCancel)
            .unwrap()
            .losses()
            .len(),
        output.losses().len()
    );
    limits.diagnostics -= 1;
    assert_eq!(
        inert::render(&document, &Policy::TextOnlyV1, &limits, &NeverCancel)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    fn work_and_depth(node: &DomNode, depth: usize) -> (usize, usize) {
        let attributes = match &node.value {
            NodeValue::Element { attributes, .. } => attributes.len(),
            _ => 0,
        };
        let mut work = 1 + attributes;
        let mut deepest = depth;
        for child in node
            .children
            .iter()
            .chain(node.template.iter().map(Box::as_ref))
        {
            let (child_work, child_depth) = work_and_depth(child, depth + 1);
            work += child_work;
            deepest = deepest.max(child_depth);
        }
        (work, deepest)
    }
    let (work, depth) = work_and_depth(document.tree(), 0);
    for limit_depth in [false, true] {
        limits = Limits::bounded();
        if limit_depth {
            limits.depth = depth as u64;
        } else {
            limits.units = work as u64;
        }
        assert!(inert::render(&document, &Policy::TextOnlyV1, &limits, &NeverCancel).is_ok());
        if limit_depth {
            limits.depth -= 1;
        } else {
            limits.units -= 1;
        }
        assert_eq!(
            inert::render(&document, &Policy::TextOnlyV1, &limits, &NeverCancel)
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
    }
    for select in 0..6 {
        let mut limits = Limits::bounded();
        match select {
            0 => limits.units = 1,
            1 => limits.depth = 1,
            2 => limits.diagnostics = 1,
            3 => limits.memory_bytes = 1,
            4 => limits.input_resource_bytes = 1,
            _ => limits.depth = 65, // No caller-selected unbounded recursion.
        }
        assert_eq!(
            inert::render(&document, &Policy::TextOnlyV1, &limits, &NeverCancel)
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
    }
    let empty = parse(b"");
    assert!(render(&empty).bytes().is_empty());
}

#[test]
fn cancellation_is_checked_at_entry_and_inside_both_native_walks_and_output() {
    struct Counting {
        calls: Cell<usize>,
        cancel_at: usize,
    }
    impl Cancellation for Counting {
        fn is_cancelled(&self) -> bool {
            let calls = self.calls.get() + 1;
            self.calls.set(calls);
            calls >= self.cancel_at
        }
    }
    let source = format!(
        "<pre>{}</pre><template><p>{}</p></template>",
        "é &amp; &lt;".repeat(2000),
        "removed".repeat(1000)
    );
    let document = parse(source.as_bytes());
    let count = Counting {
        calls: Cell::new(0),
        cancel_at: usize::MAX,
    };
    let complete =
        inert::render(&document, &Policy::TextOnlyV1, &Limits::bounded(), &count).unwrap();
    assert!(!complete.bytes().is_empty());
    let calls = count.calls.get();
    assert!(calls > 100);
    for cancel_at in [1, 20, calls * 3 / 4, calls - 1] {
        let cancel = Counting {
            calls: Cell::new(0),
            cancel_at,
        };
        assert_eq!(
            inert::render(&document, &Policy::TextOnlyV1, &Limits::bounded(), &cancel)
                .unwrap_err()
                .disposition,
            Disposition::Cancelled
        );
    }
}
