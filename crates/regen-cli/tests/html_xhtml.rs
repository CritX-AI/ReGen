// SPDX-License-Identifier: Apache-2.0
//! Exercise the registry with the CLI's actual native fragment reader.
#![cfg(all(feature = "html-convert", feature = "xhtml"))]

use regen_core::{
    Cancellation, NeverCancel,
    contracts::{DiagnosticPhase, Disposition, Limits},
};
use regen_formats::{
    Context, Profile, convert_plain, html_conversion::Reader, measure::Observation, route::Route,
    rules,
};
use regen_render::html::conversion::READER;
use std::{cell::Cell, collections::BTreeSet};

type Test = Result<(), Box<dyn std::error::Error>>;
const HTML: Profile = Profile::Html;
const XHTML: Profile = Profile::Xhtml;

fn document(body: &str) -> String {
    format!("<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>{body}</body></html>\n")
}

fn context() -> Context<'static> {
    Context {
        html: Some(&READER),
        ..Context::default()
    }
}

fn convert(
    from: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> regen_core::Result<Vec<u8>> {
    let to = if from == HTML { XHTML } else { HTML };
    let route =
        Route::select(None, from, to).ok_or_else(|| regen_core::Error::missing("body route"))?;
    convert_plain(
        route.key().0,
        from,
        to,
        bytes,
        &context(),
        limits,
        cancel,
        true,
    )
}

#[test]
fn decoded_body_survives_in_both_directions() -> Test {
    let input = concat!(
        " <H1 id=top>Grüße &amp; 世界</H1>\n<p class='a b' data-n='2' lang='de'>",
        "<a title='x&amp;y' href='/q?a=1&amp;b=2'>A&nbsp;B</a><br>  <em>c</em></p>",
        "<hr/><ol start='3'><li><strong>e</strong></li><li><code>&lt;x&gt;</code></li></ol>",
        "<img alt='a &quot; b' src='photo.png'><div><span>more</span></div>\n\n"
    );
    let expected = concat!(
        " <h1 id=\"top\">Grüße &amp; 世界</h1>\n<p class=\"a b\" data-n=\"2\" lang=\"de\">",
        "<a href=\"/q?a=1&amp;b=2\" title=\"x&amp;y\">A\u{a0}B</a><br/>  <em>c</em></p>",
        "<hr/><ol start=\"3\"><li><strong>e</strong></li><li><code>&lt;x&gt;</code></li></ol>",
        "<img alt=\"a &quot; b\" src=\"photo.png\"/><div><span>more</span></div>\n\n"
    );
    for limits in [Limits::bounded(), Limits::native_documentation()] {
        let xml = convert(HTML, input.as_bytes(), &limits, &NeverCancel)?;
        assert_eq!(xml, document(expected).as_bytes());
        let restored = convert(XHTML, &xml, &limits, &NeverCancel)?;
        assert_eq!(restored, expected.replace("/>", ">").as_bytes());
        assert!(regen_formats::measure::laws::values_equal_in(
            HTML,
            input.as_bytes(),
            &restored,
            &context(),
            &limits,
            &NeverCancel
        )?);
        for fragment in [
            "",
            " \t\n",
            "é",
            "<p></p><p></p>",
            "<br><hr>",
            "<pre>\n\n  x\n</pre>",
            "<code>a  b</code>  ",
        ] {
            let xml = convert(HTML, fragment.as_bytes(), &limits, &NeverCancel)?;
            assert_eq!(
                convert(XHTML, &xml, &limits, &NeverCancel)?,
                fragment.as_bytes()
            );
        }
        assert_eq!(
            convert(HTML, b"", &limits, &NeverCancel)?,
            b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><body/></html>\n"
        );
        let canonical = document(
            "<p/><div><a href=\"/q\" title=\"x&amp;y\"/></div><span title=\"a&#x9;b&#xA;c\"> \u{a0}&amp;nbsp;\n</span>",
        );
        for link in [
            "<a title='x&amp;y' href='/q'></a>",
            "<a href='/q' title='x&#38;y'></a>",
        ] {
            let input = format!(
                "<p></p><div>{link}</div><span title='a&#9;b&#10;c'> &nbsp;&amp;nbsp;\r\n</span>"
            );
            assert_eq!(
                convert(HTML, input.as_bytes(), &limits, &NeverCancel)?,
                canonical.as_bytes()
            );
        }
        let xml = "<?xml version='1.0'?>\n<html xmlns='http://www.w3.org/1999/xhtml'>\n <head> </head>\n<body>\n<pre>\nx</pre><p title='a&#x9;b&#10;c'>&nbsp;<![CDATA[ & ]]>&lt;</p><br></br><span/></body>\n</html>";
        assert_eq!(
            convert(XHTML, xml.as_bytes(), &limits, &NeverCancel)?,
            "\n<pre>\n\nx</pre><p title=\"a&#x9;b&#xA;c\">\u{a0} &amp; &lt;</p><br><span></span>"
                .as_bytes()
        );
        let xml = "<html xmlns='http://www.w3.org/1999/xhtml'><head/><body/></html>";
        assert_eq!(convert(XHTML, xml.as_bytes(), &limits, &NeverCancel)?, b"");
    }
    Ok(())
}

#[test]
fn unsupported_body_material_is_not_discarded() -> Test {
    let limits = Limits::bounded();
    let mut seen = BTreeSet::new();
    let mut refuse_bytes = |from: Profile, input: &[u8], code: &str| -> Test {
        let error = convert(from, input, &limits, &NeverCancel)
            .err()
            .ok_or("unexpected success")?;
        assert_eq!(error.code, code, "{input:?}: {error}");
        if code == "html_xhtml_relation" {
            // These fragments fail the generated HTML parser, not the XML reader.
            assert_eq!(error.phase, DiagnosticPhase::Comparison);
            assert_eq!(error.offset, None);
        } else {
            assert!(
                error.offset.is_some_and(|at| at <= input.len() as u64),
                "{input:?}: {error}"
            );
        }
        seen.insert((from.id(), error.code));
        Ok(())
    };
    for from in [HTML, XHTML] {
        refuse_bytes(from, b"\xff", "utf8")?;
    }
    let mut refuse = |from, input: &str, code: &str| refuse_bytes(from, input.as_bytes(), code);
    let oversized = format!("<p data-{}='x'></p>", "a".repeat(252));
    refuse(HTML, &oversized, "limit_exceeded")?;
    refuse(XHTML, &document(&oversized), "limit_exceeded")?;
    for input in ["<p>\x0c</p>", "<p title='\x0c'>x</p>"] {
        refuse(HTML, input, "html_xhtml_character")?;
    }
    for (input, code) in [
        ("<script>run()</script>", "html_xhtml_element"),
        ("<style>p {color:red}</style>", "html_xhtml_element"),
        ("<p onclick='x'>x</p>", "html_xhtml_attribute"),
        (
            "<a href='java&#9;script:run()'>x</a>",
            "html_xhtml_attribute",
        ),
        ("<img src='data:text/plain,x'/>", "html_xhtml_attribute"),
    ] {
        refuse(HTML, input, code)?;
        refuse(XHTML, &document(input), code)?;
    }
    for name in ["svg", "math"] {
        let foreign = format!("<{name}></{name}>");
        refuse(HTML, &foreign, "html_xhtml_node")?;
        refuse(XHTML, &document(&foreign), "html_xhtml_element")?;
        refuse(
            XHTML,
            &document(&format!("<{name} xmlns='urn:other'/>")),
            "html_xhtml_node",
        )?;
    }
    for input in [
        "<p>a<p>b",
        "<p><div>x</div></p>",
        "<ul><li>a<li>b</ul>",
        "<b><i>x</b></i>",
        "<a><a>x</a></a>",
        "<table><tr><td>x</td></tr></table>",
        "<p a='1' A='2'>x</p>",
        "<html><body>x</body></html>",
        "<p/>",
        "</br>",
        "<!--note-->",
        "<p>\0</p>",
        "<p>&copy</p>",
    ] {
        refuse(HTML, input, "html_xhtml_structure")?;
    }
    for envelope in [
        "<head><title>x</title></head><body/>",
        "<head id='x'/><body/>",
        "<body id='x'/>",
        "<body/><head/>",
        "<body/><body/>",
        "<head/>",
        "x<body/>",
        "<body/>x",
        "<body/><!--x-->",
        "<body><?p x?></body>",
        "<body><p xmlns='urn:other'/></body>",
    ] {
        let xml = format!("<html xmlns='http://www.w3.org/1999/xhtml'>{envelope}</html>");
        let code = if envelope.contains("urn:other") {
            "html_xhtml_node"
        } else {
            "html_xhtml_envelope"
        };
        refuse(XHTML, &xml, code)?;
    }
    for (xml, code) in [
        ("<r/>", "xhtml_root"),
        ("<html><body/></html>", "xhtml_root"),
        ("<html xmlns='urn:other'><body/></html>", "xhtml_root"),
        (
            "<html xmlns='http://www.w3.org/1999/xhtml' lang='en'><body/></html>",
            "html_xhtml_envelope",
        ),
        (
            "<!DOCTYPE html><html xmlns='http://www.w3.org/1999/xhtml'><body/></html>",
            "html_xhtml_envelope",
        ),
        (
            "<?xml version='1.0' standalone='yes'?><html xmlns='http://www.w3.org/1999/xhtml'><body/></html>",
            "html_xhtml_envelope",
        ),
        ("<r/><r/>", "xml_syntax"),
        ("", "xml_syntax"),
        ("<r>&#0;</r>", "xml_character"),
        ("<p:r/>", "xml_namespace"),
        ("<?xml version='1.1'?><r/>", "xml_version"),
        (
            "<?xml version='1.0' encoding='latin1'?><r/>",
            "xml_encoding",
        ),
        ("<!DOCTYPE r []><r/>", "xml_internal_subset"),
    ] {
        refuse(XHTML, xml, code)?;
    }
    for (body, code) in [
        ("<br>lost</br>", "html_xhtml_void"),
        ("<p><div>x</div></p>", "html_xhtml_relation"),
        ("<a><a>inner</a></a>", "html_xhtml_relation"),
        ("<p>A&bogus;</p>", "xml_entity"),
        ("<p><br></p>", "xml_syntax"),
        ("<p xml:lang='en'/>", "html_xhtml_attribute"),
    ] {
        refuse(XHTML, &document(body), code)?;
    }
    let mut declared = BTreeSet::new();
    for (from, to) in [(HTML, XHTML), (XHTML, HTML)] {
        let route = Route::select(None, from, to).ok_or("missing route")?;
        let table = rules::adapter(route.key().0, from, to).ok_or("missing table")?;
        for row in table.rules {
            if let rules::Effect::Refused { code } = row.effect {
                declared.insert((from.id(), code));
            }
        }
    }
    // A mismatch in generated XML would be a writer or reader defect: the
    // writer admits only XML names and characters and escapes every value.
    assert!(declared.remove(&(HTML.id(), "html_xhtml_relation")));
    assert_eq!(seen, declared);
    Ok(())
}

#[test]
fn body_refusals_own_only_source_locations() -> Test {
    for (body, code, location) in [
        ("<p>α</p><script/>", "html_xhtml_element", "<script"),
        (
            "<p>α</p><a href='bad:link'/>",
            "html_xhtml_attribute",
            "bad:",
        ),
    ] {
        let input = document(body);
        let error = convert(XHTML, input.as_bytes(), &Limits::bounded(), &NeverCancel)
            .err()
            .ok_or("unexpected success")?;
        assert_eq!(error.code, code);
        assert_eq!(
            error.offset,
            Some(input.find(location).ok_or("span")? as u64)
        );
    }
    // Depth two admits the HTML element but not <html><body><p/> in the product.
    let limits = Limits {
        depth: 2,
        ..Limits::bounded()
    };
    let error = convert(HTML, b"<p></p>", &limits, &NeverCancel)
        .err()
        .ok_or("unexpected success")?;
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(error.offset, None);
    assert_eq!(error.phase, DiagnosticPhase::Comparison);
    Ok(())
}

#[test]
fn body_read_back_uses_product_bytes_and_remaining_storage() -> Test {
    let xml = document("<p>x</p>");
    let cdata = document(&format!("<![CDATA[{}]]>", "&".repeat(32)));
    let escaped = "&amp;".repeat(32);
    for (from, to, input, expected) in [
        (HTML, XHTML, "<p>x</p>", xml.as_str()),
        (XHTML, HTML, cdata.as_str(), escaped.as_str()),
    ] {
        let n = input.len() as u64;
        let m = expected.len() as u64;
        assert!(n < m);
        let limits = Limits {
            stream_bytes: n,
            input_resource_bytes: n,
            output_bytes: m,
            ..Limits::bounded()
        };
        let mode = Route::select(None, from, to)
            .ok_or("missing route")?
            .key()
            .0;
        let plain = |limits: &Limits| convert(from, input.as_bytes(), limits, &NeverCancel);
        let recorded = |limits: &Limits| {
            Observation::convert(
                mode,
                Some(true),
                from,
                to,
                input.as_bytes(),
                &context(),
                limits,
                &NeverCancel,
            )
            .map(|step| step.output)
        };
        for result in [plain(&limits), recorded(&limits)] {
            assert_eq!(result?, expected.as_bytes());
        }
        for smaller in [
            Limits {
                stream_bytes: n - 1,
                ..limits
            },
            Limits {
                input_resource_bytes: n - 1,
                ..limits
            },
            Limits {
                output_bytes: m - 1,
                ..limits
            },
        ] {
            for result in [plain(&smaller), recorded(&smaller)] {
                assert_eq!(
                    result.err().map(|error| error.disposition),
                    Some(Disposition::LimitExceeded)
                );
            }
        }
    }

    // The XML reader needs its input plus 4096 bytes beside the live HTML
    // tree. Cap the buffer at its exact length so no spare capacity is held.
    let mut limits = Limits {
        output_bytes: xml.len() as u64,
        ..Limits::bounded()
    };
    let mut source = 0;
    READER.body(b"<p>x</p>", &limits, &NeverCancel, &mut |_, cost| {
        source = cost;
        Ok(())
    })?;
    limits.memory_bytes = source + limits.output_bytes + 4096;
    assert_eq!(
        convert(HTML, b"<p>x</p>", &limits, &NeverCancel)?,
        xml.as_bytes()
    );
    limits.memory_bytes -= 1;
    assert_eq!(
        convert(HTML, b"<p>x</p>", &limits, &NeverCancel)
            .err()
            .map(|error| error.disposition),
        Some(Disposition::LimitExceeded)
    );
    Ok(())
}

#[test]
fn limits_and_cancellation_apply_to_the_read_back_too() -> Test {
    struct Stop(Cell<usize>);
    impl Cancellation for Stop {
        fn is_cancelled(&self) -> bool {
            let left = self.0.get();
            self.0.set(left.saturating_sub(1));
            left == 0
        }
    }
    for count in [63, 64, 65] {
        let attributes: String = (0..count).map(|i| format!(" data-n{i}='x'")).collect();
        let fragment = format!("<p{attributes}>x</p>");
        let xml = document(&fragment);
        for (from, input) in [(HTML, &fragment), (XHTML, &xml)] {
            let result = convert(from, input.as_bytes(), &Limits::bounded(), &NeverCancel);
            if count > 64 {
                assert_eq!(
                    result.err().map(|error| error.disposition),
                    Some(Disposition::LimitExceeded)
                );
            } else {
                let text = String::from_utf8(result?)?;
                assert_eq!(text.matches("data-n").count(), count);
            }
        }
    }
    let fragment = "<p>x</p>";
    let xml = document(fragment);
    for (from, to, input, expected) in [
        (HTML, XHTML, fragment, xml.as_str()),
        (XHTML, HTML, &xml, fragment),
    ] {
        let limits = Limits::bounded();
        let convert = |limits: &Limits, cancel: &dyn Cancellation| {
            convert(from, input.as_bytes(), limits, cancel)
        };
        let refused = |limits: &Limits, cancel: &dyn Cancellation| {
            convert(limits, cancel).err().map(|error| error.disposition)
        };
        let limited = Some(Disposition::LimitExceeded);
        for bytes in [expected.len(), expected.len() + 1] {
            let budget = Limits {
                output_bytes: bytes as u64,
                units: 1,
                ..limits
            };
            assert_eq!(convert(&budget, &NeverCancel)?, expected.as_bytes());
        }
        assert_eq!(
            refused(
                &Limits {
                    output_bytes: expected.len() as u64 - 1,
                    ..limits
                },
                &NeverCancel
            ),
            limited
        );
        assert_eq!(
            refused(
                &Limits {
                    stream_bytes: input.len() as u64 - 1,
                    ..limits
                },
                &NeverCancel
            ),
            limited
        );
        assert_eq!(
            refused(
                &Limits {
                    memory_bytes: 4096,
                    ..limits
                },
                &NeverCancel
            ),
            limited
        );
        assert_eq!(
            refused(&Limits { depth: 2, ..limits }, &NeverCancel),
            limited
        );
        assert_eq!(
            convert(&Limits { depth: 3, ..limits }, &NeverCancel)?,
            expected.as_bytes()
        );
        let count = Stop(Cell::new(usize::MAX));
        assert_eq!(convert(&limits, &count)?, expected.as_bytes());
        for remaining in [0, usize::MAX - count.0.get() - 3] {
            assert_eq!(
                refused(&limits, &Stop(Cell::new(remaining))),
                Some(Disposition::Cancelled)
            );
        }
        let mode = Route::select(None, from, to)
            .ok_or("missing route")?
            .key()
            .0;
        let measured = Observation::convert(
            mode,
            Some(true),
            from,
            to,
            input.as_bytes(),
            &context(),
            &Limits { units: 1, ..limits },
            &NeverCancel,
        );
        assert_eq!(measured.err().map(|error| error.disposition), limited);
        assert_eq!(
            convert_plain(
                mode,
                from,
                to,
                input.as_bytes(),
                &Context::default(),
                &limits,
                &NeverCancel,
                true
            )
            .err()
            .map(|error| error.disposition),
            Some(Disposition::DependencyIncomplete)
        );
    }
    Ok(())
}
