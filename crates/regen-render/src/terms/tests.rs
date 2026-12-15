// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_core::{NeverCancel, capacity::SiteCapacity, contracts::Disposition};

const EXAMPLE: &[u8] = include_bytes!("../../../../examples/glossary/docs/glossary.json");

fn decode(bytes: &[u8]) -> Result<Glossary> {
    Glossary::decode(bytes, &Limits::bounded(), &NeverCancel)
}
fn example() -> Glossary {
    decode(EXAMPLE).unwrap()
}
/// A glossary of `entries` (a JSON array), with "trust roots" protected.
fn with(entries: &str) -> String {
    format!(
        r#"{{"format":"regen.glossary/1","id":"t","title":"T","language":"en","domains":[{{"id":"d","label":"D"}}],"protected":["trust roots"],"entries":{entries}}}"#
    )
}
/// One auto entry; `extra` is appended inside the object.
fn entry(id: &str, term: &str, extra: &str) -> String {
    format!(
        r#"{{"id":"{id}","term":"{term}","forms":{{}},"match":"auto","definition":"About {term}.","domains":[],"level":"basic","related":[]{extra}}}"#
    )
}
fn refusal(source: &str) -> String {
    let error = decode(source.as_bytes()).unwrap_err();
    format!("{}: {}", error.code, error.message)
}
/// Each marked form on `page` as (text, entry id).
fn marked(page: &Page<'_>, text: &str) -> Vec<(String, String)> {
    page.scan(text)
        .into_iter()
        .filter_map(|found| match found {
            Found::Term { range, id, .. } => Some((text[range].to_owned(), id.to_owned())),
            _ => None,
        })
        .collect()
}
fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(text, id)| ((*text).to_owned(), (*id).to_owned()))
        .collect()
}

#[test]
fn identifier_routes_tokens_and_normalized_byte_budget() -> Result<()> {
    for s in ["R1", "T-", "REQ_1", &format!("R{}", "0".repeat(127))] {
        assert!(Identifiers::valid(s), "{s}");
    }
    for s in [
        "",
        "R",
        "123",
        "R A",
        "x.y",
        "α1",
        "_A2",
        &format!("R{}", "0".repeat(128)),
    ] {
        assert!(!Identifiers::valid(s), "{s}");
    }
    let ids = BTreeMap::from([("REQ_1".into(), 0)]);
    for path in [
        "https://example.test/",
        "/index.html",
        "a#b",
        "bad/../x",
        "a\\b",
    ] {
        assert!(Identifiers::new(&ids, vec![path.into()], 128).is_err());
    }
    let links = Identifiers::new(&ids, vec![String::new()], 50)?;
    assert_eq!(
        links
            .annotate("REQ_10 xREQ_1 a.REQ_1 REQ_1/x REQ_1::f REQ_1.", false)?
            .as_deref(),
        Some("REQ_10 xREQ_1 a.REQ_1 REQ_1/x REQ_1::f <a href=\"#ID-REQ_1\">REQ_1</a>.")
    );
    assert!(
        matches!(links.href("REQ_1"),Err(e) if e.code=="limit_exceeded" && e.message.contains("normalized_bytes"))
    );
    Ok(())
}

#[test]
fn glossary_definition_links_whole_code_ids_only() -> Result<()> {
    let source = with(&format!("[{}]", entry("reader", "reader", "")))
        .replace("About reader.", "Use `G1`, not `G10`.");
    let glossary = decode(source.as_bytes())?;
    let ids = BTreeMap::from([("G1".into(), 0)]);
    let links = Identifiers::new(&ids, vec!["../goals/index.html".into()], 128)?;
    let mut page = glossary.page("glossary.md");
    page.set_identifiers(&links);
    let output = glossary.render_page(
        &page,
        PageParts {
            body: &mut |_, s| Ok(s.to_owned()),
            source: &mut |_, s| Ok(s.href.clone()),
        },
    )?;
    assert!(output.html.contains(
        "<a href=\"../goals/index.html#ID-G1\"><code>G1</code></a>, not <code>G10</code>"
    ));
    Ok(())
}

#[test]
fn the_example_is_accepted_with_its_counts() {
    let glossary = example();
    let summary = glossary.summary();
    assert_eq!(summary["entries"], 11);
    assert_eq!(summary["instances"], 2);
    assert_eq!(summary["explicit"], 1);
    assert_eq!(summary["domains"], 3);
    assert_eq!(summary["protected"], 1);
    assert_eq!(summary["sha256"], regen_core::sha256(EXAMPLE));
    assert!(glossary.undecided().is_empty());
    assert_eq!(
        glossary
            .concept(glossary.entry("aou-2").unwrap())
            .unwrap()
            .id,
        "assumption-of-use"
    );
    assert_eq!(
        glossary
            .instances("assumption-of-use")
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        ["aou-1", "aou-2"]
    );
    // The schema is the published contract of the same format.
    let schema: Value = serde_json::from_slice(SCHEMA).unwrap();
    assert_eq!(schema["properties"]["format"]["const"], FORMAT);
}

#[test]
fn closed_json_refuses_duplicates_unknown_members_nulls_and_numbers() {
    let valid = with(&format!("[{}]", entry("packet", "packet", "")));
    decode(valid.as_bytes()).unwrap();
    let duplicate = valid.replacen(r#""title":"T","#, r#""title":"T","title":"U","#, 1);
    assert!(
        refusal(&duplicate).contains("duplicate"),
        "{}",
        refusal(&duplicate)
    );
    let unknown = with(&format!(
        "[{}]",
        entry("packet", "packet", r#","colour":"blue""#)
    ));
    assert!(
        refusal(&unknown).contains("unknown field `colour`"),
        "{}",
        refusal(&unknown)
    );
    let null = with(&format!(
        "[{}]",
        entry("packet", "packet", r#","qualifier":null"#)
    ));
    assert!(refusal(&null).contains("null is outside"));
    let number = valid.replace(r#""level":"basic""#, r#""level":1"#);
    assert!(refusal(&number).contains("numbers are outside"));
    let twice = with(&format!(
        "[{},{}]",
        entry("packet", "packet", ""),
        entry("packet", "bundle", "")
    ));
    assert!(refusal(&twice).contains("entry id packet is used twice"));
    let empty = with("[]");
    assert!(refusal(&empty).contains("at least one entry"));
}

#[test]
fn a_form_two_auto_entries_claim_where_both_apply_is_refused_naming_both() {
    let message = refusal(&with(&format!(
        "[{},{}]",
        entry("review-pcx", "review", ""),
        entry("review-wire", "review", "")
    )));
    for part in ["\"review\"", "review-pcx", "review-wire", "contexts"] {
        assert!(message.contains(part), "{part}: {message}");
    }
    // A plural of one equal to the term of another collides as well.
    let message = refusal(&with(&format!(
        "[{},{}]",
        entry("element", "element", r#","forms":{"plural":["elements"]}"#)
            .replace(r#""forms":{},"#, ""),
        entry("elements", "elements", "")
    )));
    assert!(
        message.contains("\"elements\"") && message.contains("element and elements"),
        "{message}"
    );
    // Disjoint contexts admit one word in two senses; so does an explicit entry.
    decode(
        with(&format!(
            "[{},{}]",
            entry("one", "element", r#","contexts":["!case/**"]"#),
            entry("two", "element", r#","contexts":["case/**"]"#)
        ))
        .as_bytes(),
    )
    .unwrap();
    decode(
        with(&format!(
            "[{},{}]",
            entry("one", "element", ""),
            entry("two", "element", "").replace("\"auto\"", "\"explicit\"")
        ))
        .as_bytes(),
    )
    .unwrap();
    // Exact forms that differ do not collide; an exact and an insensitive one do.
    decode(
        with(&format!(
            "[{},{}]",
            entry("lean", "Lean", r#","case":"sensitive""#),
            entry("lean-adjective", "LEAN", r#","case":"sensitive""#)
        ))
        .as_bytes(),
    )
    .unwrap();
    assert!(
        refusal(&with(&format!(
            "[{},{}]",
            entry("lean", "Lean", r#","case":"sensitive""#),
            entry("lean-adjective", "lean", "")
        )))
        .contains("\"lean\"")
    );
    // Within one entry a form is listed once.
    let message = refusal(&with(&format!(
        "[{}]",
        entry("packet", "packet", "").replace(r#""forms":{}"#, r#""forms":{"aliases":["Packet"]}"#)
    )));
    assert!(
        message.contains("lists the form \"Packet\" twice (as term and as alias)"),
        "{message}"
    );
    // A protected phrase is never also an auto form.
    assert!(
        refusal(&with(&format!(
            "[{}]",
            entry("trust-root", "trust roots", "")
        )))
        .contains("protected phrase \"trust roots\"")
    );
}

#[test]
fn every_reference_resolves() {
    let cases = [
        (
            entry("packet", "packet", "").replace(r#""related":[]"#, r#""related":["missing"]"#),
            "relates to missing",
        ),
        (
            entry("packet", "packet", "").replace(r#""related":[]"#, r#""related":["packet"]"#),
            "to itself",
        ),
        (
            entry("packet", "packet", r#","instance_of":"missing""#),
            "instance of missing",
        ),
        (
            entry("packet", "packet", "").replace("About packet.", "See [[missing|it]]."),
            "[[missing|…]] names no entry",
        ),
        (
            entry("packet", "packet", "").replace("About packet.", "See [[packet|it]"),
            "is not closed",
        ),
        (
            entry("packet", "packet", "").replace(r#""domains":[]"#, r#""domains":["nowhere"]"#),
            "undeclared domain nowhere",
        ),
        (
            entry("packet", "packet", r#","contexts":["docs/**"]"#)
                .replace("\"auto\"", "\"explicit\""),
            "an explicit entry has none",
        ),
        (
            entry("packet", "packet", r#","contexts":["docs/[a]"]"#),
            "reserved character",
        ),
        (
            entry("packet", "packet", r#","contexts":["docs/a**"]"#),
            "stands alone",
        ),
        (entry("packet", "packet  two", ""), "single spaces"),
        (entry("packet", "packet [x]", ""), "bracket"),
        (entry("Packet", "packet", ""), "lowercase letters"),
        (
            entry(
                "packet",
                "packet",
                r#","source":{"label":"Spec","href":"javascript:alert(1)"}"#,
            ),
            "only https and relative",
        ),
    ];
    for (entry, expected) in cases {
        let message = refusal(&with(&format!("[{entry}]")));
        assert!(message.contains(expected), "{expected}: {message}");
    }
    let message = refusal(&with(&format!(
        "[{},{},{}]",
        entry("concept", "concept", ""),
        entry("first", "first", r#","instance_of":"concept""#),
        entry("second", "second", r#","instance_of":"first""#)
    )));
    assert!(message.contains("not itself an instance"), "{message}");
    let message = refusal(&with(&format!("[{}]", entry("d", "domain clash", ""))));
    assert!(
        message.contains("one namespace of page anchors"),
        "{message}"
    );
}

#[test]
fn ceilings_follow_the_capacity_and_name_the_one_that_admits() {
    assert_eq!(
        GlossaryLimits::of(&Limits::bounded()),
        GlossaryLimits {
            bytes: 1_048_576,
            entries: 2_048,
            forms: 32,
            form_bytes: 256,
            definition_bytes: 1_024,
            body_bytes: 16_384,
            domains: 64,
            protected: 512,
            contexts: 16,
            related: 64
        }
    );
    let large = GlossaryLimits::of(&SiteCapacity::LargeV1.limits());
    assert_eq!(
        (
            large.bytes,
            large.entries,
            large.forms,
            large.definition_bytes
        ),
        (4_194_304, 8_192, 128, 4_096)
    );
    // 2049 entries: above bounded, within large.
    let entries: Vec<String> = (0..2_049)
        .map(|index| entry(&format!("e{index}"), &format!("term {index}"), ""))
        .collect();
    let source = with(&format!("[{}]", entries.join(",")));
    let error = decode(source.as_bytes()).unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    for part in [
        "glossary entries: 2049",
        "ceiling of 2048",
        "the large capacity admits it (--capacity large)",
    ] {
        assert!(error.message.contains(part), "{part}: {}", error.message);
    }
    let large_limits = SiteCapacity::LargeV1.limits();
    assert_eq!(
        Glossary::decode(source.as_bytes(), &large_limits, &NeverCancel)
            .unwrap()
            .entries()
            .len(),
        2_049
    );
    // A definition above its ceiling names the entry.
    let long = format!(
        "[{}]",
        entry("packet", "packet", "").replace("About packet.", &"word ".repeat(300))
    );
    let message = refusal(&with(&long));
    assert!(
        message.contains(
            "entry packet definition: 1500 bytes is above this capacity's ceiling of 1024 bytes"
        ),
        "{message}"
    );
    // Above the largest file ceiling no named capacity admits the input.
    let error = Glossary::decode(&vec![b' '; 4_194_305], &large_limits, &NeverCancel).unwrap_err();
    assert!(
        error.message.contains("no named capacity admits it"),
        "{}",
        error.message
    );
}

#[test]
fn forms_match_whole_words_longest_first_with_their_case_rules() {
    let glossary = example();
    let page = glossary.page("index.md");
    assert_eq!(
        marked(
            &page,
            "Packets, a packet and the PACKET; a subpacket or packetizer is not."
        ),
        pairs(&[
            ("Packets", "packet"),
            ("packet", "packet"),
            ("PACKET", "packet")
        ])
    );
    // Abbreviations and exact entries match as written; AoU-12 holds the abbreviation AoU only.
    assert_eq!(
        marked(
            &page,
            "AoU, aou, AOU, AoUs, AoU-1, aou-1, AoU-12 and AoU-2."
        ),
        pairs(&[
            ("AoU", "assumption-of-use"),
            ("AoUs", "assumption-of-use"),
            ("AoU-1", "aou-1"),
            ("AoU", "assumption-of-use"),
            ("AoU-2", "aou-2")
        ])
    );
    // The longest form wins; a run of white space, a line break included, is one space.
    assert_eq!(
        marked(
            &page,
            "Assumptions  of\nuse, an assurance case, its GSN and goal structuring notation."
        ),
        pairs(&[
            ("Assumptions  of\nuse", "assumption-of-use"),
            ("assurance case", "assurance-case"),
            ("GSN", "gsn"),
            ("goal structuring notation", "gsn")
        ])
    );
    // A protected phrase hides the shorter form inside it; elsewhere that form is marked.
    let found = page.scan("Use trust roots, then the roots.");
    assert!(matches!(found[0], Found::Protected { .. }));
    assert_eq!(
        marked(&page, "Use trust roots, then the roots."),
        pairs(&[("roots", "root")])
    );
    // Explicit-only entries are never recognised in prose.
    assert!(marked(&page, "The critic and the critics.").is_empty());
}

#[test]
fn contexts_select_the_sense_of_a_word_per_page() {
    let glossary = example();
    let home = glossary.page("index.md");
    let case = glossary.page("case/argument.md");
    assert_eq!(
        marked(&home, "Each element."),
        pairs(&[("element", "element")])
    );
    assert_eq!(
        marked(&case, "Each element."),
        pairs(&[("element", "element-of-an-argument")])
    );
    assert_eq!(home.excluded(), ["element-of-an-argument"]);
    assert_eq!(case.excluded(), ["element"]);
    assert!(glossary.applies("element", "a/b.md") && !glossary.applies("element", "case/b/c.md"));
    assert!(!glossary.applies("critic", "index.md"));
    // A page outside the glossary's directory: no positive glob reaches it.
    assert!(
        glossary.applies("element", "../README.md")
            && !glossary.applies("element-of-an-argument", "../case/a.md")
    );
}

#[test]
fn globs_match_segments_and_their_overlap_is_decided_exactly() {
    let contexts = |globs: &[&str]| {
        glob::Contexts::parse(
            &globs
                .iter()
                .map(|glob| (*glob).to_owned())
                .collect::<Vec<_>>(),
        )
        .unwrap()
    };
    for (globs, path, expected) in [
        (&["docs/**"][..], "docs/a.md", true),
        (&["docs/**"], "docs/x/y.md", true),
        (&["docs/**"], "doc/a.md", false),
        (&["**/case/**"], "case/a.md", true),
        (&["**/case/**"], "docs/case/x/a.md", true),
        (&["**/case/**"], "docs/showcase/a.md", false),
        (&["*.md"], "a.md", true),
        (&["*.md"], ".hidden.md", true),
        // A wildcard never matches a `.` or `..` segment; only `**` leaves the directory.
        (&["*/*.md"], "../README.md", false),
        (&["*/case/*.md"], "../case/a.md", false),
        (&["*"], "..", false),
        (&["**/*.md"], "../README.md", true),
        (&["**/case/*.md"], "../../case/a.md", true),
        (&["*.md"], "x/a.md", false),
        (&["docs/*/index.md"], "docs/x/index.md", true),
        (&["docs/*/index.md"], "docs/x/y/index.md", false),
        (&["docs/?.md"], "docs/a.md", true),
        (&["docs/?.md"], "docs/ab.md", false),
        (&["**"], "anything/at/all.md", true),
        (&["!docs/case/**"], "docs/a.md", true),
        (&["!docs/case/**"], "docs/case/a.md", false),
        (&["docs/**", "!docs/drafts/**"], "docs/drafts/a.md", false),
        (&[], "any.md", true),
    ] {
        assert_eq!(contexts(globs).applies(path), expected, "{globs:?} {path}");
    }
    for (first, second, expected) in [
        (&["docs/**"][..], &["!docs/**"][..], Some(false)),
        (&["docs/*.md"], &["docs/a*"], Some(true)),
        (&["a/**"], &["b/**"], Some(false)),
        (&[], &[], Some(true)),
        (&["!x.md"], &["x.md"], Some(false)),
        (&["**/case/**"], &["docs/*/a.md"], Some(true)),
        (&["docs/**", "!docs/a/**"], &["docs/a/*.md"], Some(false)),
    ] {
        assert_eq!(
            glob::overlap(&contexts(first), &contexts(second), OVERLAP_BUDGET),
            expected,
            "{first:?} {second:?}"
        );
    }
    // Globs whose automata grow exponentially exhaust the budget: undecided, not refused.
    let wide = |letter: char| format!("*{letter}{}", "?".repeat(14));
    assert_eq!(
        glob::overlap(
            &contexts(&[&wide('a')]),
            &contexts(&[&wide('b')]),
            OVERLAP_BUDGET
        ),
        None
    );
}

#[test]
fn an_undecided_overlap_leaves_the_form_unmarked_and_reported_where_both_apply() {
    let source = with(&format!(
        "[{},{}]",
        entry("one", "review", r#","contexts":["docs/**"]"#),
        entry("two", "review", r#","contexts":["docs/a/**"]"#)
    ));
    // Decided exactly, the overlap refuses; with no budget it is left to the page.
    assert!(refusal(&source).contains("one and two"));
    let glossary =
        Glossary::decode_within(source.as_bytes(), &Limits::bounded(), &NeverCancel, 1).unwrap();
    assert_eq!(
        glossary.undecided(),
        [["one".to_owned(), "two".to_owned(), "review".to_owned()]]
    );
    let shared = glossary.page("docs/a/x.md");
    assert_eq!(
        shared.scan("A review."),
        [Found::Ambiguous {
            range: 2..8,
            ids: vec!["one", "two"]
        }]
    );
    let mut record = Record::default();
    assert_eq!(
        shared
            .annotate(
                "A review, a review.",
                &Links { glossary: "g.html" },
                &mut record
            )
            .unwrap(),
        None
    );
    assert_eq!(
        record.ambiguous,
        BTreeMap::from([(
            (
                "review".to_owned(),
                vec!["one".to_owned(), "two".to_owned()]
            ),
            2
        )])
    );
    // Where only one applies it is marked.
    let alone = glossary.page("docs/b.md");
    assert_eq!(marked(&alone, "A review."), pairs(&[("review", "one")]));
}

#[test]
fn unicode_words_and_marks_decide_boundaries() {
    let glossary = decode(
        with(&format!(
            "[{},{},{}]",
            entry("overview", "Übersicht", ""),
            entry("cafe", "cafe", ""),
            entry("dotted", "İstanbul", "")
        ))
        .as_bytes(),
    )
    .unwrap();
    let page = glossary.page("a.md");
    assert_eq!(
        marked(&page, "Die übersicht, ÜBERSICHT; Übersichten nicht."),
        pairs(&[("übersicht", "overview"), ("ÜBERSICHT", "overview")])
    );
    // A combining mark continues a word: cafe + U+0301 is not cafe.
    assert!(marked(&page, "cafe\u{301} au lait").is_empty());
    assert_eq!(marked(&page, "cafe_x cafe."), pairs(&[("cafe", "cafe")]));
    // Lowercase mapping per character: İ folds to i + U+0307, so plain istanbul does not match.
    assert_eq!(
        marked(&page, "İstanbul, istanbul."),
        pairs(&[("İstanbul", "dotted")])
    );
}

#[test]
fn explicit_references_follow_the_workflow_markup() {
    assert_eq!(
        references("See [[packet|the packet]] and [[aou-1|AoU-1]].").unwrap(),
        [
            Piece::Text("See "),
            Piece::Reference {
                id: "packet",
                display: "the packet"
            },
            Piece::Text(" and "),
            Piece::Reference {
                id: "aou-1",
                display: "AoU-1"
            },
            Piece::Text("."),
        ]
    );
    assert_eq!(references("").unwrap(), [Piece::Text("")]);
    // A reference starts only where [[ is followed by an entry id and |: other brackets are text.
    for text in [
        "[[packet]]",
        "[[Packet|a]]",
        "a ]] b",
        r#"[["elements:plan", "pass"]]"#,
        "[[ x|y]]",
    ] {
        assert_eq!(references(text).unwrap(), [Piece::Text(text)], "{text}");
    }
    assert_eq!(
        references("[[[packet|it]]]").unwrap(),
        [
            Piece::Text("["),
            Piece::Reference {
                id: "packet",
                display: "it"
            },
            Piece::Text("]")
        ]
    );
    // Once started it must be whole.
    for (text, expected) in [
        ("[[packet|a|b]]", "must be written [[id|text]]"),
        ("[[packet| ]]", "must be written [[id|text]]"),
        ("[[packet|a [b]]]", "without brackets or bars"),
        ("[[packet|a", "not closed"),
        ("[[a|[[b|c]]", "without brackets or bars"),
    ] {
        let message = references(text).unwrap_err().message;
        assert!(message.contains(expected), "{text}: {message}");
    }
}

#[test]
fn annotation_writes_escaped_inert_marks_and_reference_links() {
    let glossary = example();
    let page = glossary.page("index.md");
    let links = Links {
        glossary: "../glossary/index.html",
    };
    let mut record = Record::default();
    let html = page
        .annotate(
            "<packet> & [[critic|the critic]] or GSN",
            &links,
            &mut record,
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        html,
        "&lt;<span class=\"regen-term\" data-term=\"packet\">packet</span>&gt; &amp; <a class=\"regen-term-ref\" data-term=\"critic\" href=\"../glossary/index.html#critic\">the critic</a> or <span class=\"regen-term\" data-term=\"gsn\">GSN</span>"
    );
    assert_eq!((record.terms, record.references), (2, 1));
    assert_eq!(
        record
            .entries
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["critic", "gsn", "packet"]
    );
    // Nothing recognised: the caller keeps its own rendering.
    assert_eq!(
        page.annotate("Plain words & signs.", &links, &mut record)
            .unwrap(),
        None
    );
    // An unknown or malformed reference refuses.
    assert!(
        page.annotate("[[nothing|x]]", &links, &mut record)
            .unwrap_err()
            .message
            .contains("names no glossary entry")
    );
    assert!(
        page.annotate("[[packet|the packet", &links, &mut record)
            .is_err()
    );
    // Brackets that start no reference stay text around the marks.
    assert_eq!(
        page.annotate(r#"[["packet", 1]]"#, &links, &mut record)
            .unwrap()
            .unwrap(),
        "[[\"<span class=\"regen-term\" data-term=\"packet\">packet</span>\", 1]]"
    );
    // An entry's own text leaves its own forms unmarked.
    let html = page
        .annotate_own(
            "A packet holds packets and a manifest.",
            &links,
            &mut record,
            "packet",
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        html,
        "A packet holds packets and a <span class=\"regen-term\" data-term=\"manifest\">manifest</span>."
    );
}

#[test]
fn the_glossary_page_groups_entries_and_nests_instances() {
    let glossary = example();
    let page = glossary.page("glossary.md");
    let mut bodies = Vec::new();
    let mut body = |entry: &Entry, markdown: &str| -> Result<String> {
        bodies.push(entry.id.clone());
        Ok(format!("<p>{} bytes of Markdown</p>\n", markdown.len()))
    };
    let mut source =
        |_: &Entry, source: &Source| -> Result<String> { Ok(format!("resolved/{}", source.href)) };
    let rendered = glossary
        .render_page(
            &page,
            PageParts {
                body: &mut body,
                source: &mut source,
            },
        )
        .unwrap();
    assert_eq!(bodies, ["packet", "assumption-of-use"]);
    let ids: Vec<&str> = rendered
        .headings
        .iter()
        .map(|heading| heading.id.as_str())
        .collect();
    assert_eq!(ids, ["handoff", "use", "argument", OTHER_TERMS]);
    let html = &rendered.html;
    for id in [
        "packet",
        "manifest",
        "root",
        "element",
        "element-of-an-argument",
        "assurance-case",
        "gsn",
        "assumption-of-use",
        "aou-1",
        "aou-2",
        "critic",
    ] {
        assert_eq!(html.matches(&format!(" id=\"{id}\"")).count(), 1, "{id}");
        assert!(rendered.anchors.contains(id));
    }
    // Instances sit inside their concept's entry.
    let concept = html.find("id=\"assumption-of-use\"").unwrap();
    let instances = html
        .find("<dl class=\"regen-glossary-instances\">")
        .unwrap();
    assert!(concept < instances && instances < html.find("id=\"aou-1\"").unwrap());
    assert!(html.contains(
        "<dt><dfn>root</dfn> <span class=\"regen-glossary-qualifier\">(of a packet)</span></dt>"
    ));
    assert!(html.contains("<p class=\"regen-glossary-forms\">Plural: assumptions of use; Abbreviation: AoU; Abbreviation plural: AoUs</p>"));
    assert!(html.contains(
        "Defined in <a href=\"resolved/https://scsc.uk/gsn\">GSN Community Standard</a>"
    ));
    assert!(html.contains("Related: <a class=\"regen-term-ref\" data-term=\"manifest\" href=\"#manifest\">manifest</a>"));
    // Definitions are annotated for this page; a reference in one links its entry on the page.
    assert!(html.contains("The JSON file of a <a class=\"regen-term-ref\" data-term=\"packet\" href=\"#packet\">packet</a>"));
    // A code span of a definition is code, never marked.
    assert!(html.contains(", <code>packet.json</code>, that names every file"));
    assert!(
        html.contains(
            "One closed <span class=\"regen-term\" data-term=\"manifest\">manifest</span>"
        )
    );
    // The group heading names a domain once; an entry states only its others.
    assert!(!html.contains("Also in: The handoff"));
    assert_eq!(rendered.record.references, 2);
}

#[test]
fn the_browser_data_is_a_script_without_markup_characters() {
    let glossary = example();
    let data = glossary.data();
    assert_eq!(data["format"], DATA_FORMAT);
    assert_eq!(data["entries"].as_array().unwrap().len(), 11);
    assert!(
        data["entries"][0].get("body").is_none() && data["entries"][0].get("related").is_none()
    );
    assert_eq!(data["entries"][8]["case"], "sensitive");
    let script = glossary.data_script().unwrap();
    assert!(
        script.starts_with("// regen.glossary-data/1 of the glossary example-handoff (sha256 ")
    );
    assert!(script.contains("\nwindow.RegenTermsData = {") && script.ends_with("};\n"));
    let source = with(&format!(
        "[{}]",
        entry("tag", "tag", "").replace("About tag.", "Writes </script> & more.")
    ));
    let script = decode(source.as_bytes()).unwrap().data_script().unwrap();
    assert!(
        !script[script.find('=').unwrap()..].contains(['<', '>', '&']),
        "{script}"
    );
    assert!(script.contains("Writes \\u003c/script\\u003e \\u0026 more."));
}

#[test]
fn empty_members_may_be_omitted_and_definitions_hold_code_spans() {
    let minimal = r#"{"format":"regen.glossary/1","id":"m","title":"M","language":"en","entries":[{"id":"aou-1","term":"AoU-1","match":"auto","case":"sensitive","definition":"Holds `sha256` identities, see [[aou-1|itself]].","level":"specialist"}]}"#;
    let glossary = decode(minimal.as_bytes()).unwrap();
    let entry = glossary.entry("aou-1").unwrap();
    assert!(entry.forms.is_empty() && entry.domains.is_empty() && entry.related.is_empty());
    assert_eq!(
        inlines(&entry.definition).unwrap(),
        [
            Inline::Text("Holds "),
            Inline::Code("sha256"),
            Inline::Text(" identities, see "),
            Inline::Reference {
                id: "aou-1",
                display: "itself"
            },
            Inline::Text("."),
        ]
    );
    // Brackets inside code are code, not a reference.
    assert_eq!(
        inlines("a `[[x|y]]` b").unwrap(),
        [
            Inline::Text("a "),
            Inline::Code("[[x|y]]"),
            Inline::Text(" b")
        ]
    );
    // A reference's display may hold code; a code span may hold brackets.
    assert_eq!(
        inlines("[[aou-1|`AoU-1`]] holds, as `[[x]]` says").unwrap(),
        [
            Inline::Reference {
                id: "aou-1",
                display: "`AoU-1`"
            },
            Inline::Text(" holds, as "),
            Inline::Code("[[x]]"),
            Inline::Text(" says"),
        ]
    );
    let mut html = String::new();
    matcher::code_text(&mut html, "`a<b>` and c");
    assert_eq!(html, "<code>a&lt;b&gt;</code> and c");
    assert_eq!(inlines("a ]] b").unwrap(), [Inline::Text("a ]] b")]);
    assert!(
        inlines("[[aou-1|`AoU-1]] x")
            .unwrap_err()
            .message
            .contains("no backtick closes")
    );
    assert!(refusal(&minimal.replace("`sha256`", "`sha256")).contains("no backtick closes"));
    assert!(refusal(&minimal.replace("`sha256`", "``")).contains("code span is empty"));
    // `exact` is not a case rule; `sensitive` is.
    assert!(
        refusal(&minimal.replace("\"sensitive\"", "\"exact\"")).contains("unknown variant `exact`")
    );
}

#[test]
fn a_longer_form_that_holds_a_protected_phrase_is_not_marked() {
    let glossary = decode(
        with(&format!(
            "[{},{},{}]",
            entry("trust-roots-anchor", "trust roots anchor", ""),
            entry("anchor", "anchor", ""),
            entry("roots", "roots", "")
        ))
        .as_bytes(),
    )
    .unwrap();
    let page = glossary.page("index.md");
    let text = "Pin the trust roots anchor, then the anchor and the roots.";
    assert_eq!(page.scan(text)[0], Found::Protected { range: 8..26 });
    assert_eq!(
        marked(&page, text),
        pairs(&[("anchor", "anchor"), ("roots", "roots")])
    );
    let mut record = Record::default();
    page.annotate(text, &Links { glossary: "g.html" }, &mut record)
        .unwrap();
    assert_eq!((record.terms, record.protected), (2, 1));
}
