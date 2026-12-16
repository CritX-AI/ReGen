// SPDX-License-Identifier: Apache-2.0
//! Page compaction: what is removed, what stays byte-exact, the whitespace and
//! script guards, the relation that checks every output, and generated pages.
#![cfg(feature = "html")]
#![expect(
    clippy::unwrap_used,
    reason = "fixture parses and generator conversions are test assertions"
)]
use regen_core::{NeverCancel, contracts::Limits};
use regen_render::compact::css::stylesheet_guard;
use regen_render::html::{
    self, HtmlDocument, ParsePolicy,
    compact::{
        self, Comments, Compaction, DifferenceKind, EditKind, Options, Reason, TextWhitespace,
    },
};

fn parse(bytes: &[u8]) -> HtmlDocument<'_> {
    html::parse(
        bytes,
        "page",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap()
}
fn page(body: &str) -> String {
    format!("<!DOCTYPE html><html><head><title>t</title></head><body>{body}</body></html>")
}
/// Compact, check the output under the relation, check that compacting it
/// again changes nothing, and return the delivered bytes with the result.
fn deliver_with(input: &str, options: Options) -> (String, Compaction) {
    let document = parse(input.as_bytes());
    assert!(
        document.diagnostics.is_empty(),
        "fixture must be strict: {input:?} {:?}",
        document.diagnostics
    );
    let result = compact::compact(&document, options, &Limits::bounded());
    let output = match &result {
        Compaction::Compacted(compacted) => compacted.bytes.clone(),
        Compaction::Unchanged(_) => input.as_bytes().to_vec(),
    };
    assert!(output.len() <= input.len());
    let verdict = compact::check(
        &document,
        &output,
        options,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        verdict,
        Ok(()),
        "{input:?} -> {:?}",
        String::from_utf8_lossy(&output)
    );
    let again = parse(&output);
    assert!(
        matches!(
            compact::compact(&again, options, &Limits::bounded()),
            Compaction::Unchanged(ref unchanged) if unchanged.reason == Reason::NothingToRemove
        ),
        "a second compaction changed {:?}",
        String::from_utf8_lossy(&output)
    );
    (String::from_utf8(output).unwrap(), result)
}
fn deliver(input: &str) -> String {
    deliver_with(input, Options::default()).0
}
fn rejected(input: &str, output: &str, options: Options) -> DifferenceKind {
    let document = parse(input.as_bytes());
    let verdict = compact::check(
        &document,
        output.as_bytes(),
        options,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    verdict.err().map_or_else(
        || unreachable!("accepted {input:?} -> {output:?}"),
        |difference| difference.kind,
    )
}

// Rule 2.1: what is removed.

#[test]
fn comments_whitespace_in_tags_and_text_runs_go() {
    assert_eq!(
        deliver(&page(
            "<div   class=\"a\"    id='b'   >\n\n  <p>one   two\t\tthree</p>  <!-- note -->\n</div  >"
        )),
        page("<div class=\"a\" id='b'>\n<p>one two three</p>\n</div>")
    );
    assert_eq!(
        deliver(&page("<input\n  disabled\n  ><br   ><a\nhref=x>y</a>")),
        page("<input disabled><br><a\nhref=x>y</a>")
    );
}
#[test]
fn a_run_with_a_line_end_becomes_one_line_feed_and_otherwise_one_space() {
    assert_eq!(deliver(&page("<p>a \n \n b</p>")), page("<p>a\nb</p>"));
    assert_eq!(deliver(&page("<p>a  \t  b</p>")), page("<p>a b</p>"));
    assert_eq!(deliver(&page("<p>a\tb c\nd</p>")), page("<p>a\tb c\nd</p>"));
}
#[test]
fn crlf_runs_become_one_line_feed() {
    assert_eq!(deliver(&page("<p>a\r\n\r\nb</p>")), page("<p>a\nb</p>"));
    assert_eq!(deliver(&page("<p>a\r\nb</p>")), page("<p>a\nb</p>"));
    assert_eq!(deliver(&page("<p>a\rb</p>")), page("<p>a\rb</p>"));
}
#[test]
fn a_comment_between_two_text_nodes_joins_their_run() {
    assert_eq!(deliver(&page("<p>a <!-- c --> b</p>")), page("<p>a b</p>"));
    assert_eq!(deliver(&page("<p>a<!-- c -->b</p>")), page("<p>ab</p>"));
    assert_eq!(
        deliver(&page("<p>a\n<!--c-->\n\nb</p>")),
        page("<p>a\nb</p>")
    );
    assert_eq!(deliver(&page("<p>a\t<!--c-->b</p>")), page("<p>a\tb</p>"));
    assert_eq!(
        deliver(&page("<p>a <!--x--><!--y--> <!--z-->b</p>")),
        page("<p>a b</p>")
    );
}
#[test]
fn conditional_bang_and_include_comments_stay() {
    for kept in [
        "<!--[if IE]><p>x</p><![endif]-->",
        "<!--[endif]-->",
        "<!--<![endif]-->",
        "<!--! licence -->",
        "<!--#include virtual=\"x\" -->",
    ] {
        let input = page(&format!("<p>a</p>{kept}<!-- gone --><p>b</p>"));
        assert_eq!(deliver(&input), page(&format!("<p>a</p>{kept}<p>b</p>")));
    }
}
#[test]
fn a_comment_that_would_join_markup_or_a_reference_stays() {
    for kept in ["&<!--x-->amp;", "&am<!--x-->p;"] {
        let input = page(&format!("<p>{kept}</p>"));
        assert_eq!(deliver(&input), input);
    }
    let options = Options {
        text_whitespace: false,
    };
    let input = page("<p>a\r<!--x-->\nb</p>");
    assert_eq!(deliver_with(&input, options).0, input);
    assert_eq!(deliver(&input), page("<p>a\nb</p>"));
}
#[test]
fn tag_whitespace_before_a_self_closing_solidus() {
    assert_eq!(deliver(&page("<img alt=x   />")), page("<img alt=x />"));
    assert_eq!(
        deliver(&page("<img alt=\"x\"   />")),
        page("<img alt=\"x\"/>")
    );
    assert_eq!(deliver(&page("<img alt='x' />")), page("<img alt='x'/>"));
    assert_eq!(deliver(&page("<br   />")), page("<br />"));
    assert_eq!(deliver(&page("<img alt=x/>")), page("<img alt=x/>"));
}
#[test]
fn a_line_end_inside_a_quoted_value_stays() {
    assert_eq!(
        deliver(&page("<a title=\"x\n\n  y\"   href=\"z\" >w</a>")),
        page("<a title=\"x\n\n  y\" href=\"z\">w</a>")
    );
}
#[test]
fn protected_and_foreign_text_stays_byte_exact() {
    for kept in [
        "<pre>  a\n\n  b  </pre>",
        "<pre><b>  a  </b>\n\n</pre>",
        "<textarea>  a  \n\n b</textarea>",
        "<listing>  a  \n\n b</listing>",
        "<svg><text x=\"1\">  a   b  </text>\n\n</svg>",
        "<math><mi>  x  </mi>\n\n</math>",
        "<noscript></noscript><iframe>  a   b  </iframe>",
    ] {
        let input = page(kept);
        assert_eq!(deliver(&input), input);
    }
    let input = "<!DOCTYPE html><html><head><title>  A   B  </title></head><body></body></html>";
    assert_eq!(deliver(input), input);
    assert_eq!(
        deliver(&page("<p>a  b</p><pre>a  b</pre><p>a  b</p>")),
        page("<p>a b</p><pre>a  b</pre><p>a b</p>")
    );
    assert_eq!(
        deliver(&page("<svg><path d=\"M0 0\"/></svg><p>a  b</p>")),
        page("<svg><path d=\"M0 0\"/></svg><p>a b</p>")
    );
}
#[test]
fn comments_inside_protected_elements_and_noscript_stay() {
    for kept in [
        "<pre><!--c-->\nx</pre>",
        "<pre>a<!--c-->b</pre>",
        "<noscript><!--c--><p>x</p></noscript>",
    ] {
        let input = page(kept);
        assert_eq!(deliver(&input), input);
    }
}
#[test]
fn comments_in_svg_go_and_svg_whitespace_stays() {
    assert_eq!(
        deliver(&page("<svg>\n  <!-- icon -->\n  <g></g>\n</svg>")),
        page("<svg>\n  \n  <g></g>\n</svg>")
    );
}
#[test]
fn nbsp_form_feed_and_references_next_to_runs_stay() {
    assert_eq!(
        deliver(&page("<p>a  \u{a0}  b</p>")),
        page("<p>a \u{a0} b</p>")
    );
    assert_eq!(
        deliver(&page("<p>a  &#32;  b</p>")),
        page("<p>a &#32; b</p>")
    );
    assert_eq!(
        deliver(&page("<p>a  &nbsp;\n\n&amp;  b</p>")),
        page("<p>a &nbsp;\n&amp; b</p>")
    );
    assert_eq!(deliver(&page("<p>a  \x0c  b</p>")), page("<p>a \x0c b</p>"));
    assert_eq!(
        deliver(&page("<p>a\u{2003}\u{2003}b</p>")),
        page("<p>a\u{2003}\u{2003}b</p>")
    );
}
#[test]
fn doctype_names_values_and_optional_tags_stay() {
    let input = "<!DOCTYPE   html>\n<HTML><HEAD><TITLE>t</TITLE></HEAD><BODY><UL><LI CLASS=A>a<LI>b</UL><P ID='x&amp;y'>c</BODY></HTML>";
    assert_eq!(deliver(input), input);
}

// Rule 2.4: inline content is delivered byte-exact.

#[test]
fn inline_scripts_styles_and_their_attributes_are_byte_exact() {
    let script = "<script>  var a  =  1;\n\n  <!-- x -->  </script>";
    let module = "<script type=\"module\">  import  x  from \"./x.js\";  </script>";
    let data = "<script type=\"application/ld+json\">  {\"a\" :  1}  </script>";
    let style = "<style>  p  {  color : red  }  </style>";
    let attributes = "style=\"color :  red\"  onclick=\"a  =  1;  b()\"";
    let input = format!(
        "<!DOCTYPE html><html><head><title>t</title>{style}{script}</head><body><p {attributes}>x  y</p>{module}{data}</body></html>"
    );
    let output = deliver(&input);
    for exact in [
        script,
        module,
        data,
        style,
        "style=\"color :  red\"",
        "onclick=\"a  =  1;  b()\"",
    ] {
        assert!(output.contains(exact), "{exact} in {output}");
    }
    assert!(output.contains(">x y</p>"));
}

// Rule 2.2 and decision F: the whitespace guard.

#[test]
fn a_page_declaring_pre_line_keeps_both_line_ends() {
    let input = "<!DOCTYPE html><html><head><title>t</title><style>p{color:red;white-space:pre-line}</style></head><body><p>a\n\nb</p>  <!-- c -->  <p  >x</p></body></html>";
    let (output, result) = deliver_with(input, Options::default());
    assert!(output.contains("<p>a\n\nb</p>  "), "{output}");
    assert!(
        output.contains("<p>x</p>"),
        "tag whitespace still goes: {output}"
    );
    assert!(
        !output.contains("<!-- c -->"),
        "comments still go: {output}"
    );
    let Compaction::Compacted(compacted) = result else {
        unreachable!("the page has removable comments and tag whitespace")
    };
    let start = input.find("white-space").unwrap();
    assert_eq!(
        compacted.text_whitespace,
        TextWhitespace::KeptForPage(start..start + "white-space:pre-line".len())
    );
    assert!(
        compacted
            .edits
            .iter()
            .all(|edit| edit.kind != EditKind::TextWhitespace)
    );
    assert_eq!(
        rejected(input, &input.replace("a\n\nb", "a\nb"), Options::default()),
        DifferenceKind::Text
    );
}
#[test]
fn a_style_attribute_or_svg_style_declaring_preserved_whitespace_keeps_text() {
    for guard in [
        "<p style=\"white-space: pre-wrap\">x</p>",
        "<p style=\"color: red; WHITE-SPACE : Break-Spaces\">x</p>",
        "<svg><style>p { white-space&#58; pre }</style></svg>",
        "<div style=\"white-space-collapse: preserve-breaks\"></div>",
    ] {
        let input = page(&format!("{guard}<p>a  b</p>"));
        let (output, result) = deliver_with(&input, Options::default());
        assert!(output.contains("<p>a  b</p>"), "{guard}: {output}");
        assert!(
            matches!(&result, Compaction::Unchanged(unchanged) if matches!(unchanged.text_whitespace, TextWhitespace::KeptForPage(_))),
            "{guard}"
        );
    }
    let input = page("<p style=\"white-space:nowrap\">a  b</p>");
    assert_eq!(
        deliver(&input),
        page("<p style=\"white-space:nowrap\">a b</p>")
    );
}
#[test]
fn the_site_guard_keeps_text_whitespace_on_every_page() {
    let options = Options {
        text_whitespace: false,
    };
    let input = page("<p  >a \n\n b</p><!-- c -->");
    let (output, result) = deliver_with(&input, options);
    assert_eq!(output, page("<p>a \n\n b</p>"));
    let Compaction::Compacted(compacted) = result else {
        unreachable!("tag whitespace and a comment go")
    };
    assert_eq!(compacted.text_whitespace, TextWhitespace::KeptForSite);
    assert_eq!(
        rejected(&input, &page("<p>a\nb</p>"), options),
        DifferenceKind::Text
    );
}
#[test]
fn white_space_declarations_that_fire_and_that_do_not() {
    for quiet in [
        "p{white-space:normal}",
        "p { white-space : nowrap !important ; }",
        "p{white-space:inherit}a{white-space:initial}b{white-space:unset}",
        "p{white-space:revert}q{white-space: revert-layer}",
        "p{WHITE-SPACE: Collapse}",
        "p{white-space-collapse:collapse}",
        ".white-space:hover{color:red}",
        "#white-space:hover{color:red}",
        "@supports (white-space: pre-wrap) { p { color: red } }",
        "p{content:\"white-space:pre\"}",
        "/* white-space: pre */ p{}",
        "p{--white-space: pre}",
        "p{background:url(white-space:pre)}",
        "white-space:hover { color: red }",
        "white-space:normal",
        "",
    ] {
        assert_eq!(stylesheet_guard(quiet.as_bytes()), None, "{quiet}");
    }
    for (css, declaration) in [
        ("p{white-space:pre}", "white-space:pre"),
        ("p{white-space:pre-wrap}", "white-space:pre-wrap"),
        ("p{color:red;white-space:pre-line}", "white-space:pre-line"),
        ("p{white-space: break-spaces;}", "white-space: break-spaces"),
        (
            "p{white-space-collapse:preserve}",
            "white-space-collapse:preserve",
        ),
        (
            "p{white-space-collapse:preserve-breaks}",
            "white-space-collapse:preserve-breaks",
        ),
        (
            "p{white-space-collapse:preserve-spaces}",
            "white-space-collapse:preserve-spaces",
        ),
        ("p{white-space:var(--w)}", "white-space:var(--w)"),
        ("p{white-space:collapse wrap}", "white-space:collapse wrap"),
        ("p{white-space:normal nowrap}", "white-space:normal nowrap"),
        ("p{white-space:something-new}", "white-space:something-new"),
        ("p{white-space:}", "white-space:"),
        ("p{white-space:normal!ie}", "white-space:normal!ie"),
        ("p{white-sp\\61 ce: pre}", "white-sp\\61 ce: pre"),
        (
            "p{a:b}\n.x{\n  white-space /* c */ : pre-line !important\n}",
            "white-space /* c */ : pre-line !important",
        ),
        (".a{ .b{} white-space:pre }", "white-space:pre"),
        ("white-space:pre-line", "white-space:pre-line"),
    ] {
        let start = css.find(declaration).unwrap();
        assert_eq!(
            stylesheet_guard(css.as_bytes()),
            Some(start..start + declaration.len()),
            "{css}"
        );
    }
}

// Decision H: comments stay in pages a script can read.

#[test]
fn comments_stay_where_a_script_could_read_them() {
    for script in [
        "<script>f()</script>",
        "<script type=\"application/ld+json\">{}</script>",
        "<svg><script>f()</script></svg>",
        "<template><script>f()</script></template>",
        "<button onclick=\"f()\">x</button>",
        "<a href=\"javascript:f()\">x</a>",
        "<a href=\" JAVA&#9;SCRIPT:f()\">x</a>",
        "<iframe srcdoc=\"&lt;p&gt;x\"></iframe>",
    ] {
        let input = page(&format!("<p>a  <!-- c -->  b</p>{script}"));
        let (output, result) = deliver_with(&input, Options::default());
        assert!(
            output.contains("<p>a <!-- c --> b</p>"),
            "{script}: {output}"
        );
        let comments = match &result {
            Compaction::Compacted(compacted) => compacted.comments,
            Compaction::Unchanged(unchanged) => unchanged.comments,
        };
        assert_eq!(comments, Comments::KeptForScripts, "{script}");
        assert!(compact::readable_by_script(&parse(input.as_bytes())));
    }
    let input = page("<p>a  <!-- c -->  b</p><a href=\"/javascript-guide/\">x</a>");
    assert_eq!(
        deliver(&input),
        page("<p>a b</p><a href=\"/javascript-guide/\">x</a>")
    );
}

// Rule 2.3: the relation rejects every removal the rules forbid.

type Case = (&'static str, String, String, DifferenceKind);
fn all_rejected(cases: &[Case]) {
    for (name, input, output, kind) in cases {
        assert_eq!(rejected(input, output, Options::default()), *kind, "{name}");
    }
}
#[test]
fn the_relation_rejects_forbidden_removals_in_tags_and_protected_text() {
    all_rejected(&[
        (
            "space between inline elements",
            page("<b>a</b> <i>b</i>"),
            page("<b>a</b><i>b</i>"),
            DifferenceKind::Text,
        ),
        (
            "quoted attributes joined",
            page("<a href=\"x\" title=\"y\">z</a>"),
            page("<a href=\"x\"title=\"y\">z</a>"),
            DifferenceKind::OutputDiagnostic,
        ),
        (
            "unquoted attributes joined",
            page("<input class=x disabled>"),
            page("<input class=xdisabled>"),
            DifferenceKind::Attributes,
        ),
        (
            "space before a solidus after an unquoted value",
            page("<img alt=x />"),
            page("<img alt=x/>"),
            DifferenceKind::Attributes,
        ),
        (
            "text in pre",
            page("<pre>a  b</pre>"),
            page("<pre>a b</pre>"),
            DifferenceKind::Text,
        ),
        (
            "pre's first line end after a removed comment",
            page("<pre><!--c-->\nx</pre>"),
            page("<pre>\nx</pre>"),
            DifferenceKind::Comment,
        ),
        (
            "text in textarea",
            page("<textarea>a  b</textarea>"),
            page("<textarea>a b</textarea>"),
            DifferenceKind::Text,
        ),
        (
            "text in svg",
            page("<svg><text>a  b</text></svg>"),
            page("<svg><text>a b</text></svg>"),
            DifferenceKind::Text,
        ),
        (
            "text in math",
            page("<math><mi>a  b</mi></math>"),
            page("<math><mi>a b</mi></math>"),
            DifferenceKind::Text,
        ),
        (
            "text in a script",
            page("<script>a  b</script>"),
            page("<script>a b</script>"),
            DifferenceKind::Text,
        ),
        (
            "text in a style element",
            page("<style>a  b</style>"),
            page("<style>a b</style>"),
            DifferenceKind::Text,
        ),
    ]);
}
#[test]
fn the_relation_rejects_forbidden_removals_in_text_comments_and_structure() {
    all_rejected(&[
        (
            "a whole run",
            page("<p>a  b</p>"),
            page("<p>ab</p>"),
            DifferenceKind::Text,
        ),
        (
            "a line end turned into a space",
            page("<p>a\n\nb</p>"),
            page("<p>a b</p>"),
            DifferenceKind::Text,
        ),
        (
            "a single space turned into a line feed",
            page("<p>a b</p>"),
            page("<p>a\nb</p>"),
            DifferenceKind::Text,
        ),
        (
            "a non-breaking space",
            page("<p>a \u{a0} b</p>"),
            page("<p>a b</p>"),
            DifferenceKind::Text,
        ),
        (
            "a form feed",
            page("<p>a\x0c\x0cb</p>"),
            page("<p>a\x0cb</p>"),
            DifferenceKind::Text,
        ),
        (
            "a comment in a page with a script",
            page("<p>a<!--c-->b</p><script>f()</script>"),
            page("<p>ab</p><script>f()</script>"),
            DifferenceKind::Comment,
        ),
        (
            "a conditional comment",
            page("<p><!--[if IE]>x<![endif]--></p>"),
            page("<p></p>"),
            DifferenceKind::Comment,
        ),
        (
            "a style attribute's whitespace",
            page("<p style=\"a:  b\">x</p>"),
            page("<p style=\"a: b\">x</p>"),
            DifferenceKind::Attributes,
        ),
        (
            "an event handler's whitespace",
            page("<p onclick=\"a  b\">x</p>"),
            page("<p onclick=\"a b\">x</p>"),
            DifferenceKind::Attributes,
        ),
        (
            "the doctype",
            page("<p>x</p>"),
            "<html><head><title>t</title></head><body><p>x</p></body></html>".into(),
            DifferenceKind::OutputDiagnostic,
        ),
        (
            "an element",
            page("<p>x</p><i>y</i>"),
            page("<p>x</p><b>y</b>"),
            DifferenceKind::Element,
        ),
    ]);
    let none = Options::default();
    let input = page("<p>x</p>");
    assert_eq!(
        rejected(&input, &format!("{input} "), none),
        DifferenceKind::OutputLonger
    );
}
#[test]
fn a_difference_names_the_token_before_it() {
    for tag in ["b", "em", "span", "i"] {
        let input = page(&format!("<p   >x</p><{tag}>a</{tag}> <i>b</i>"));
        let output = input.replace("<p   >", "<p>").replace("> <i>", "><i>");
        let (a, b) = (parse(input.as_bytes()), parse(output.as_bytes()));
        let close = format!("</{tag}>");
        for text_whitespace in [true, false] {
            let difference = compact::relation(&a, &b, Options { text_whitespace }).unwrap_err();
            assert_eq!(difference.kind, DifferenceKind::Text);
            assert_eq!(
                difference.input,
                Some(input.find(&close).unwrap() + close.len())
            );
            assert_eq!(
                difference.output,
                output.find(&close).unwrap() + close.len()
            );
        }
    }
}

/// Compare two separately parsed pages; the producer and its edit list are not involved.
fn reject_in_both(input: &str, output: &str) {
    let (a, b) = (parse(input.as_bytes()), parse(output.as_bytes()));
    assert!(a.diagnostics.is_empty(), "{input:?}");
    assert!(b.diagnostics.is_empty(), "{output:?}");
    assert!(output.len() <= input.len());
    for text_whitespace in [true, false] {
        assert!(
            compact::relation(&a, &b, Options { text_whitespace }).is_err(),
            "accepted {input:?} -> {output:?} (reduce: {text_whitespace})"
        );
    }
}

#[test]
fn css_strings_and_recovered_urls_do_not_hide_line_breaks() {
    for prefix in [
        "background:url(x\"y)",
        "background:u\\72l(x'y)",
        "background:url(x\"y\\)z)",
        "content:\"a\\22\r\nb\"",
        "content:\"a\\\r\nb\"",
        "content:'a\\\r\nb'",
    ] {
        let declaration = format!("{prefix};white-space:pre-line");
        let sheet = format!("p{{{declaration}}}");
        let range = stylesheet_guard(sheet.as_bytes()).unwrap();
        assert_eq!(sheet.get(range), Some("white-space:pre-line"));
        for body in [
            format!("<style>{sheet}</style><p>a\n\nb</p>"),
            format!(
                "<p style='{}'>a\n\nb</p>",
                declaration.replace('\'', "&#39;")
            ),
        ] {
            let input = page(&body);
            reject_in_both(&input, &input.replace("a\n\nb", "a\nb"));
            assert_eq!(deliver(&input), input);
        }
    }
}

#[test]
fn an_undecodable_stylesheet_keeps_line_breaks() {
    let text = "p{white-space:pre-line}";
    let utf16: Vec<_> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    for css in [
        utf16.as_slice(),
        b"\xff\xfep\0",
        b"@charset \"shift_jis\";p{}",
        b"\x1b$B",
    ] {
        let options = Options {
            text_whitespace: stylesheet_guard(css).is_none(),
        };
        let input = page("<p>a\n\nb</p>");
        assert_eq!(
            rejected(&input, &input.replace("\n\n", "\n"), options),
            DifferenceKind::Text
        );
    }
}

#[test]
fn only_eligible_input_comments_can_disappear() {
    for (before, after) in [
        ("<pre>a<!--c-->b</pre>", "<pre>ab</pre>"),
        ("<pre><b>a<!--c-->b</b></pre>", "<pre><b>ab</b></pre>"),
        ("<listing>a<!--c-->b</listing>", "<listing>ab</listing>"),
        ("<noscript>a<!--c-->b</noscript>", "<noscript>ab</noscript>"),
        ("<p>&am<!--x-->z</p>", "<p>&amz</p>"),
        ("<p>a<!--c-->b</p>", "<p>a<!--x-->b</p>"),
        ("<p>a<!--c-->b</p>", "<p>ab<!--c--></p>"),
        ("<p                >ab</p>", "<p>a<!--c-->b</p>"),
        ("<p><!--a--><!--b--></p>", "<p><!--b--><!--a--></p>"),
    ] {
        reject_in_both(&page(before), &page(after));
    }
    let a = page("<p>a<!--one-->b<!--two-->c</p>");
    for omit in ["<!--one-->", "<!--two-->"] {
        let b = a.replace(omit, "");
        assert_eq!(
            compact::relation(
                &parse(a.as_bytes()),
                &parse(b.as_bytes()),
                Options::default()
            ),
            Ok(())
        );
    }
}

#[test]
fn raw_spelling_survives_dom_normalization() {
    for (body, before, after) in [
        ("<script   >a</script  >", "<script   >", "<script>"),
        ("<style   >p{}</style  >", "</style  >", "</style>"),
        ("<pre>a\r\nb</pre>", "\r\n", "\n"),
        ("<svg><text>a\r\nb</text></svg>", "\r\n", "\n"),
        ("<textarea>&#65;</textarea>", "&#65;", "A"),
        ("<p style='color&#58;red'>x</p>", "&#58;", ":"),
        ("<p onClick='x&#61;1'>x</p>", "&#61;", "="),
        ("<P>x</P>", "<P>", "<p>"),
        ("<br />", "<br />", "<br/>"),
        ("<input  id=x\x0c  disabled>", "  id", " id"),
    ] {
        let input = page(body);
        reject_in_both(&input, &input.replace(before, after));
        assert_eq!(deliver(&input), input);
    }
}

#[test]
fn guard_ranges_use_source_bytes_and_the_whole_value() {
    for value in [
        "var(--w)",
        "pre-line !important",
        "var(--w, var(--fallback))",
        "collapse wrap",
    ] {
        let declaration = format!("white-space:{value}");
        let input = page(&format!(
            "<style>\r\n/* x */\r\np{{{declaration} }}</style><p>a\n\nb</p>"
        ));
        let range = compact::page_white_space(&parse(input.as_bytes())).unwrap();
        assert_eq!(input.get(range), Some(declaration.as_str()));
        reject_in_both(&input, &input.replace("a\n\nb", "a\nb"));
    }
}

#[test]
fn protected_page_styles_do_not_keep_unrelated_text_whitespace() {
    for protected in [
        "<style>pre { white-space: pre-wrap } pre > code { white-space: pre }</style>",
        "<pre style='white-space:pre-line'>a  b</pre>",
        "<pre><code style='white-space-collapse:preserve-breaks'>a  b</code></pre>",
        "<textarea style='white-space:pre-line'>a  b</textarea>",
        "<svg><text style='white-space:pre-line'>a  b</text></svg>",
        "<math><mtext style='white-space:pre-line'>a  b</mtext></math>",
    ] {
        let input = page(&format!("{protected}<p>outside  text</p>"));
        assert_eq!(
            deliver(&input),
            page(&format!("{protected}<p>outside text</p>"))
        );
    }
}

#[test]
fn page_styles_that_reach_unprotected_text_report_their_source() {
    for (body, source) in [
        (
            "<style>pre, p { white-space: pre-wrap }</style><p>outside  text</p>",
            "white-space: pre-wrap",
        ),
        (
            "<svg><style>p { white-space: pre-wrap }</style></svg><p>outside  text</p>",
            "<style>",
        ),
        (
            "<p style='white-space&#58;pre-line'>outside  text</p>",
            "style='white-space&#58;pre-line'",
        ),
        (
            "<pre style='white-space:pre-wrap'>a  b</pre><p style='white-space:pre-line'>outside  text</p>",
            "style='white-space:pre-line'",
        ),
    ] {
        let input = page(body);
        let output = input.replace("outside  text", "outside text");
        let range = compact::page_white_space(&parse(input.as_bytes())).unwrap();
        assert_eq!(input.get(range), Some(source), "{body}");
        assert_eq!(deliver(&input), input);
        reject_in_both(&input, &output);
    }
}

#[test]
fn output_parse_errors_have_no_assumed_input_coordinate() {
    for tag in ["br", "img", "input", "hr"] {
        let input = page(&format!("<p                >x</p><{tag} a='x' b='y'>"));
        let output = input
            .replace("<p                >", "<p>")
            .replace("' b=", "'b=");
        let (a, b) = (parse(input.as_bytes()), parse(output.as_bytes()));
        for text_whitespace in [false, true] {
            let diff = compact::relation(&a, &b, Options { text_whitespace }).unwrap_err();
            assert_eq!(diff.kind, DifferenceKind::OutputDiagnostic);
            assert_eq!(
                diff.output,
                b.diagnostics.first().unwrap().observed_interval.start
            );
            assert_eq!(diff.input, None);
        }
    }
}

// The closed list of reasons for an unchanged page, and the bounds.

#[test]
fn unchanged_pages_carry_their_reason() {
    let reason = |input: &str, limits: &Limits| match compact::compact(
        &parse(input.as_bytes()),
        Options::default(),
        limits,
    ) {
        Compaction::Unchanged(unchanged) => Some(unchanged.reason),
        Compaction::Compacted(_) => None,
    };
    let bounded = Limits::bounded();
    assert_eq!(
        reason(&page("<p>a b</p>"), &bounded),
        Some(Reason::NothingToRemove)
    );
    assert_eq!(
        reason(&page("<p>a  b</p></div>"), &bounded),
        Some(Reason::InputDiagnostics)
    );
    let mut small = Limits::bounded();
    small.memory_bytes = 64;
    let input = page("<p>a  b</p>");
    assert_eq!(
        reason(&input, &small),
        Some(Reason::MemoryBound {
            needed: (input.len() - 1 + size_of::<compact::Edit>()) as u64,
            allowed: 16
        })
    );
    assert_eq!(Reason::NothingToRemove.name(), "nothing_to_remove");
}
#[test]
fn edits_are_ordered_disjoint_and_each_shorter_than_its_range() {
    let input = page("<div  id=a  >\n\n<!-- x -->\n<p>a  b</p>  </div  >");
    let Compaction::Compacted(compacted) = compact::compact(
        &parse(input.as_bytes()),
        Options::default(),
        &Limits::bounded(),
    ) else {
        unreachable!("the page has edits")
    };
    let mut previous = 0;
    let mut rebuilt = Vec::new();
    for edit in &compacted.edits {
        assert!(edit.range.start >= previous);
        assert!(edit.replacement.bytes().len() < edit.range.len());
        rebuilt.extend_from_slice(input.as_bytes().get(previous..edit.range.start).unwrap());
        rebuilt.extend_from_slice(edit.replacement.bytes());
        previous = edit.range.end;
    }
    rebuilt.extend_from_slice(input.as_bytes().get(previous..).unwrap());
    assert_eq!(rebuilt, compacted.bytes);
}

// Generated pages: random token sequences with random whitespace and comments.

struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(bound).unwrap()).unwrap()
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items.get(self.below(items.len())).copied().unwrap()
    }
}
struct Generator {
    random: Random,
    out: String,
}
impl Generator {
    fn whitespace(&mut self, at_least: usize) {
        let count = at_least + self.random.below(4);
        for _ in 0..count {
            let piece = self.random.pick(&[" ", " ", "\t", "\n", "\r\n", "\r"]);
            self.out.push_str(piece);
        }
    }
    fn comment(&mut self) {
        let comment = self.random.pick(&[
            "<!-- note -->",
            "<!---->",
            "<!--x-->",
            "<!--[if IE]><p>x</p><![endif]-->",
            "<!--! keep -->",
            "<!--#echo var=\"x\" -->",
        ]);
        self.out.push_str(comment);
    }
    fn words(&mut self) {
        for _ in 0..=self.random.below(3) {
            let word = self.random.pick(&[
                "a", "bc", "d\u{e9}f", "&amp;", "&#32;", "&nbsp;", "\u{a0}", "1 > 0", "x&y",
                "\u{2003}",
            ]);
            self.out.push_str(word);
            if self.random.chance(60) {
                self.whitespace(1);
            }
        }
    }
    fn gap(&mut self) {
        if self.random.chance(50) {
            self.whitespace(0);
        }
        if self.random.chance(25) {
            self.comment();
            if self.random.chance(50) {
                self.whitespace(0);
            }
        }
    }
    fn attributes(&mut self) {
        for name in ["class", "id", "title", "data-x", "lang"] {
            if !self.random.chance(25) {
                continue;
            }
            self.whitespace(1);
            let value = self
                .random
                .pick(&["=\"v  w\"", "='v'", "=v", "", "=\"a\n\nb\""]);
            self.out.push_str(name);
            self.out.push_str(value);
        }
        if self.random.chance(30) {
            self.whitespace(1);
        }
    }
    fn open(&mut self, name: &str) {
        self.out.push('<');
        self.out.push_str(name);
        self.attributes();
        self.out.push('>');
    }
    fn close(&mut self, name: &str) {
        self.out.push_str("</");
        self.out.push_str(name);
        if self.random.chance(20) {
            self.whitespace(1);
        }
        self.out.push('>');
    }
    fn phrasing(&mut self, depth: usize) {
        for _ in 0..self.random.below(4) {
            self.gap();
            match self.random.below(if depth > 3 { 2 } else { 4 }) {
                0 => self.words(),
                1 => {
                    let void = self.random.pick(&["br", "img", "wbr"]);
                    self.open(void);
                }
                _ => {
                    let name = self.random.pick(&["span", "b", "em", "i", "small", "code"]);
                    self.open(name);
                    self.phrasing(depth + 1);
                    self.close(name);
                }
            }
        }
        self.gap();
    }
    fn flow(&mut self, depth: usize) {
        for _ in 0..=self.random.below(4) {
            self.gap();
            match self.random.below(if depth > 2 { 3 } else { 10 }) {
                0 | 1 => self.phrasing(depth),
                2 => {
                    self.open("p");
                    self.phrasing(depth + 1);
                    self.close("p");
                }
                3 => {
                    let name = self.random.pick(&["pre", "textarea", "listing"]);
                    self.open(name);
                    self.words();
                    self.whitespace(0);
                    self.words();
                    self.close(name);
                }
                4 => {
                    self.open("svg");
                    self.gap();
                    self.out.push_str("<g>");
                    self.gap();
                    self.out.push_str("<text>");
                    self.words();
                    self.out.push_str("</text>");
                    self.gap();
                    self.out.push_str("<path d=\"M0  0\"/></g>");
                    self.gap();
                    self.out.push_str("</svg>");
                }
                5 => {
                    self.out.push_str("<math><mi>");
                    self.words();
                    self.out.push_str("</mi></math>");
                }
                6 => {
                    self.out.push_str("<script>  var  a = 1;\n\n  </script>");
                }
                _ => {
                    let name = self.random.pick(&["div", "section", "main", "article"]);
                    self.open(name);
                    self.flow(depth + 1);
                    self.close(name);
                }
            }
        }
        self.gap();
    }
    fn page(&mut self) -> String {
        self.out.clear();
        self.out.push_str("<!DOCTYPE html>");
        self.gap();
        self.out.push_str("<html>");
        self.gap();
        self.out.push_str("<head>");
        self.gap();
        self.out.push_str("<title> a  b </title>");
        self.gap();
        if self.random.chance(15) {
            self.out
                .push_str("<style>p { white-space: pre-line }</style>");
            self.gap();
        }
        self.out.push_str("</head>");
        self.gap();
        self.open("body");
        self.flow(0);
        if self.random.chance(10) {
            self.out.push_str("<button onclick=\"go()\">x</button>");
        }
        self.out.push_str("</body>");
        self.gap();
        self.out.push_str("</html>");
        self.gap();
        self.out.clone()
    }
}

#[test]
fn generated_pages_compact_check_and_stay_compact() {
    let mut generator = Generator {
        random: Random(0x5eed_2026_1209_0001),
        out: String::new(),
    };
    let mut kinds = [0usize; 3];
    let (mut compacted_pages, mut guarded, mut scripted) = (0, 0, 0);
    for _ in 0..600 {
        let input = generator.page();
        let (output, result) = deliver_with(&input, Options::default());
        if let Compaction::Compacted(compacted) = &result {
            compacted_pages += 1;
            assert_ne!(output, input);
            for edit in &compacted.edits {
                let index = match edit.kind {
                    EditKind::Comment => 0,
                    EditKind::TagWhitespace => 1,
                    EditKind::TextWhitespace => 2,
                };
                if let Some(count) = kinds.get_mut(index) {
                    *count += 1;
                }
            }
            guarded += usize::from(compacted.text_whitespace != TextWhitespace::Reduced);
            scripted += usize::from(compacted.comments == Comments::KeptForScripts);
        }
    }
    assert!(compacted_pages > 500, "{compacted_pages}");
    assert!(kinds.iter().all(|count| *count > 100), "{kinds:?}");
    assert!(guarded > 20 && scripted > 50, "{guarded} {scripted}");
}
#[test]
fn mutated_generated_pages_that_stay_strict_compact_and_check() {
    let mut generator = Generator {
        random: Random(0x5eed_2026_1209_0002),
        out: String::new(),
    };
    let alphabet = [
        "<", ">", "/", "=", "\"", "'", " ", "\n", "!", "-", "a", "&", ";", "#", "p", "\u{a0}",
    ];
    let mut strict = 0;
    for _ in 0..1500 {
        let mut input = generator.page();
        for _ in 0..=generator.random.below(3) {
            let mut at = generator.random.below(input.len());
            while !input.is_char_boundary(at) {
                at -= 1;
            }
            if generator.random.chance(50) {
                let mut end = (at + 1 + generator.random.below(6)).min(input.len());
                while !input.is_char_boundary(end) {
                    end += 1;
                }
                input.replace_range(at..end, "");
            } else {
                let piece = generator.random.pick(&alphabet);
                input.insert_str(at, piece);
            }
        }
        let document = parse(input.as_bytes());
        let result = compact::compact(&document, Options::default(), &Limits::bounded());
        if !document.diagnostics.is_empty() {
            assert!(matches!(
                result,
                Compaction::Unchanged(ref unchanged) if unchanged.reason == Reason::InputDiagnostics
            ));
            continue;
        }
        strict += 1;
        deliver_with(&input, Options::default());
    }
    assert!(strict > 100, "{strict}");
}
#[test]
fn arbitrary_markup_never_panics_and_never_grows() {
    let mut random = Random(0x5eed_2026_1209_0003);
    let alphabet = [
        "<", ">", "/", "=", "\"", "'", " ", "  ", "\n", "\r", "\t", "!", "--", "<!--", "-->", "a",
        "&", ";", "#", "p", "pre", "svg", "math", "script", "style", "title", "\u{a0}", "\x0c",
        "<p", "</p",
    ];
    for _ in 0..3000 {
        let mut input = String::new();
        for _ in 0..random.below(60) {
            input.push_str(random.pick(&alphabet));
        }
        let Ok(document) = html::parse(
            input.as_bytes(),
            "page",
            &ParsePolicy::document_recovery(),
            &Limits::bounded(),
            &NeverCancel,
        ) else {
            continue;
        };
        if let Compaction::Compacted(compacted) =
            compact::compact(&document, Options::default(), &Limits::bounded())
        {
            assert!(compacted.bytes.len() < input.len());
        }
        let _ = compact::page_white_space(&document);
        let _ = stylesheet_guard(input.as_bytes());
    }
}
