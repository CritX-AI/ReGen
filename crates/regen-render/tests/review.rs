// SPDX-License-Identifier: Apache-2.0
use regen_core::NeverCancel;
use regen_render::review::{Location, Note, Page, render};

#[test]
fn offline_page_shows_resolved_marks_unplaced_notes_and_source_lines() {
    let draft = "# Title\n\nalpha **beta** gamma\n\n<script>alert(1)</script>\n\nSee [x](javascript:alert(1)) and ![logo](https://example.com/a.png) <b>bold</b> [ok](https://example.com).\n";
    let note = |id, location| Note {
        id,
        location,
        severity: "major",
        kind: "issue",
        origin: "reader <one>",
        markdown: "Consider *this*.",
    };
    let notes = [
        note("A", Location::Span(9..21)),
        note("B", Location::Span(17..28)),
        note("C", Location::Unplaced("Quote occurs twice")),
    ];
    let page = Page {
        markdown: draft,
        notes: &notes,
        provenance: "revision 3",
        title: "Read <draft>",
    };
    let html = render(&page, &NeverCancel).unwrap();
    assert_eq!(render(&page, &NeverCancel).unwrap(), html);
    assert!(html.contains("id=\"m-B\">beta</mark></mark>") && html.contains("href=\"#r-A\""));
    assert_eq!(
        html.matches("<h1").count(),
        1,
        "the draft supplies the leading heading"
    );
    assert!(html.contains("Remarks not anchored") && html.contains("Quote occurs twice"));
    assert!(html.contains("draft title, L1</a>") && html.contains("draft title, L3</a>"));
    assert!(html.contains("reader &lt;one&gt;") && html.contains("<em>this</em>"));
    assert!(
        html.contains("&lt;script&gt;alert(1)&lt;/script&gt;")
            && html.contains("<a href=\"https://example.com\" rel=\"noreferrer\">ok</a>")
    );
    for absent in ["<script", "<img", "javascript:", "<b>", "@import", "url("] {
        assert!(!html.contains(absent), "{absent}");
    }
    assert!(html.contains("default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'"));
}

fn page<'a>(markdown: &'a str, notes: &'a [Note<'a>]) -> Page<'a> {
    Page {
        markdown,
        notes,
        title: "",
        provenance: "",
    }
}
fn note<'a>(id: &'a str, location: Location<'a>) -> Note<'a> {
    Note {
        id,
        location,
        kind: "",
        severity: "",
        markdown: "",
        origin: "",
    }
}

#[test]
fn components_use_the_static_page_policy_and_source_coordinates() {
    let source = "# Title\n\n## One\n\n## Two\n\nα <b>text</b>\n[x](javascript:no) ![alt](https://example.com/x)\n[end](#s-two)";
    let static_html = render(&page(source, &[]), &NeverCancel).unwrap();
    assert!(static_html.contains("§2, L7–9"));
    let changed = regen_render::review::render_blocks(source, &NeverCancel, |block| {
        assert!(static_html.contains(&format!("<div class=\"block\">{}</div>", block.html)));
        if block.id == "b4" {
            assert_eq!(
                (block.kind, block.lines, block.section),
                ("paragraph", (7, 9), Some("2"))
            );
            assert!(source[block.bytes].starts_with('α'));
            assert!(!block.html.contains("<img") && !block.html.contains("javascript:"));
        }
    })
    .unwrap();
    assert_eq!((changed.raw_html, changed.links, changed.images), (2, 1, 1));
}

#[test]
fn invalid_or_duplicate_note_ids_and_invalid_spans_refuse() {
    for notes in [
        vec![note("bad id", Location::Unplaced(""))],
        vec![
            note("a", Location::Unplaced("")),
            note("a", Location::Unplaced("")),
        ],
    ] {
        assert_eq!(
            render(&page("", &notes), &NeverCancel).unwrap_err().code,
            "review_page"
        );
    }
    for range in [0..0, 1..2, 0..1, 3..4, 4..9] {
        let notes = [note("a", Location::Span(range))];
        assert_eq!(
            render(&page("α\n\nb", &notes), &NeverCancel)
                .unwrap_err()
                .code,
            "review_page"
        );
    }
}

#[test]
fn review_limits_are_inclusive() {
    use regen_core::contracts::Disposition::LimitExceeded;
    let text = "x".repeat((4 << 20) + 1);
    let ids: Vec<_> = (0..2049).map(|i| format!("n{i}")).collect();
    let notes: Vec<_> = ids
        .iter()
        .map(|id| note(id, Location::Unplaced("")))
        .collect();
    for offset in [0, 1, 2] {
        let results = [
            render(&page(&text[..(4 << 20) - 1 + offset], &[]), &NeverCancel),
            render(&page("", &notes[..2047 + offset]), &NeverCancel),
            render(
                &Page {
                    provenance: &text[..(2 << 20) - 1 + offset],
                    ..page("", &[])
                },
                &NeverCancel,
            ),
        ];
        for result in results {
            if offset == 2 {
                assert_eq!(result.unwrap_err().disposition, LimitExceeded);
            } else {
                assert!(result.unwrap().ends_with("</html>\n"));
            }
        }
    }
}

#[test]
fn cancelled_empty_draft_does_not_emit_a_page_or_block() {
    struct Cancelled;
    impl regen_core::Cancellation for Cancelled {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    assert_eq!(
        render(&page("", &[]), &Cancelled).unwrap_err().code,
        "cancelled"
    );
    assert_eq!(
        regen_render::review::render_blocks("", &Cancelled, |_| panic!("cancelled"))
            .unwrap_err()
            .code,
        "cancelled"
    );
}
