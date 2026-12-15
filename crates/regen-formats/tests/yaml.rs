// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "yaml")]
//! The YAML reader on the plain path charges what it keeps as it keeps it,
//! and each hostile shape is refused by its own named limit.
use regen_core::contracts::{Disposition, Limits};
use regen_formats::{
    source::{Refusal, RunPath, take_refusal},
    yaml::{Document, Kind},
};
use std::fmt::Write as _;

/// The refusal of a parse that must refuse, or a stand-in that the assertions after it reject.
fn refusal<T>(result: regen_core::Result<T>) -> regen_core::Error {
    result
        .err()
        .unwrap_or_else(|| regen_core::Error::invalid("accepted", "the document was accepted"))
}
fn plain() -> Limits {
    RunPath::Plain.limits(&Limits::bounded())
}
/// `count` repetitions of what `item` writes for each index, one after the other.
fn repeated(count: usize, item: impl Fn(&mut String, usize)) -> String {
    (0..count).fold(String::new(), |mut text, index| {
        item(&mut text, index);
        text
    })
}
/// The generator's record shape (`examples/transformations/scale_inputs.py`) until `target` bytes.
fn records(target: usize) -> String {
    let mut out = String::from("module:\n  requirements:\n");
    let mut i = 0;
    while out.len() < target {
        let _ = write!(
            out,
            "    - id: R{i:07}\n      module: {}\n      text: |-\n        Module {}, channel Δ{}: verify the sensor output at {} °C.\n      priority: {}\n      verifies:\n        - R{:07}\n      samples:\n        - - - - - - - - {}\n      valid: true\n      reading: {}.25\n",
            i / 50,
            i / 50,
            i % 13,
            i % 1000,
            i % 10,
            i.max(1) - 1,
            i % 1000,
            i % 1000
        );
        i += 1;
    }
    out
}
/// The refusal the thread recorded for `error`, which must be a limit with the reader's words `what`.
fn refused(error: &regen_core::Error, what: &str) -> Option<Refusal> {
    assert_eq!(
        (error.disposition, error.message.as_str()),
        (Disposition::LimitExceeded, what)
    );
    take_refusal()
}

#[test]
fn a_document_of_more_than_a_megabyte_parses_under_the_default_budget() -> regen_core::Result<()> {
    let input = records(1_250_000);
    let document = Document::parse(input.as_bytes(), &plain())?;
    assert!(matches!(&document.root().kind, Kind::Mapping(root) if root.len() == 1));
    // The same document on the evidence path is still counted against the unit ceiling.
    let mut evidence = Limits::bounded();
    evidence.units = 1000;
    assert_eq!(
        refusal(Document::parse(input.as_bytes(), &evidence)).message,
        "source unit population"
    );
    Ok(())
}

#[test]
fn nodes_without_aliases_are_not_expansion_on_the_plain_path() -> regen_core::Result<()> {
    let input = format!("[{}0]", "1, ".repeat(2000));
    let mut limits = plain();
    limits.expansion_nodes = 1000;
    let document = Document::parse(input.as_bytes(), &limits)?;
    assert!(
        document
            .serialize(&limits, &regen_core::NeverCancel)
            .is_ok()
    );
    // The evidence path counts every node, as it always did.
    let mut evidence = Limits::bounded();
    evidence.expansion_nodes = 1000;
    assert_eq!(
        refusal(Document::parse(input.as_bytes(), &evidence)).message,
        "YAML expansion nodes"
    );
    Ok(())
}

#[test]
fn alias_expansion_is_refused_by_its_node_ceiling() {
    let mut input = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
    for level in 1..9 {
        let previous = level - 1;
        let aliases = vec![format!("*a{previous}"); 10].join(", ");
        let _ = writeln!(input, "a{level}: &a{level} [{aliases}]");
    }
    let _ = take_refusal();
    let refusal = refused(
        &refusal(Document::parse(input.as_bytes(), &plain())),
        "YAML expansion nodes",
    );
    assert_eq!(
        refusal.map(|refusal| (refusal.limit, refusal.allowed)),
        Some(("expansion_nodes", 1_000_000))
    );
    assert!(refusal.is_some_and(|refusal| refusal.observed > refusal.allowed));
}

#[test]
fn deep_nesting_is_refused_by_its_depth() {
    // Flow collections deeper than the depth limit are refused by the parser library's nesting limit,
    // which the reader sets to it, as they were before.
    let input = format!("{}x{}", "[".repeat(65), "]".repeat(65));
    let error = refusal(Document::parse(input.as_bytes(), &plain()));
    let depth = refused(&error, "YAML depth");
    assert_eq!(
        depth.map(|r| (r.limit, r.observed, r.allowed)),
        Some(("depth", 65, 64))
    );
    let flat = format!("{}x{}", "[".repeat(64), "]".repeat(64));
    let _ = take_refusal();
    let refusal = refused(
        &refusal(Document::parse(format!("a: {flat}").as_bytes(), &plain())),
        "YAML depth",
    );
    assert_eq!(
        refusal.map(|refusal| (refusal.limit, refusal.observed, refusal.allowed)),
        Some(("depth", 65, 64))
    );
}

/// One scalar of about `bytes` source bytes in `style`.
fn scalar(style: &str, bytes: usize) -> String {
    match style {
        "literal" => format!("text: |\n{}", "  line of text\n".repeat(bytes / 15)),
        "folded" => format!("text: >\n{}", "  line of text\n".repeat(bytes / 15)),
        "quoted" => format!("text: \"{}\"\n", "escaped\\ttext ".repeat(bytes / 14)),
        _ => format!("text: {}\n", "word ".repeat(bytes / 5)),
    }
}

#[test]
fn a_quoted_scalar_does_not_charge_its_trailing_comment_as_value_text() -> regen_core::Result<()> {
    let limits = Limits {
        memory_bytes: 4 << 20,
        ..plain()
    };
    for (open, close) in [("\"", "\""), ("'", "'")] {
        let input = format!("key: {open}é{close} # {}\nnext: ok", "x".repeat(1 << 20));
        Document::parse(input.as_bytes(), &limits)?;
    }
    Ok(())
}

#[test]
fn one_huge_scalar_is_refused_before_it_is_decoded_whole() {
    let mut limits = plain();
    limits.memory_bytes = 4 << 20;
    // One scalar may extend over a sixth of what the budget has left: here about 600 KB.
    for style in ["literal", "folded", "quoted", "plain"] {
        assert!(
            Document::parse(scalar(style, 400 * 1024).as_bytes(), &limits).is_ok(),
            "{style}"
        );
        let _ = take_refusal();
        let refusal = refused(
            &refusal(Document::parse(
                scalar(style, 1200 * 1024).as_bytes(),
                &limits,
            )),
            "YAML scalar storage",
        );
        assert_eq!(
            refusal.map(|refusal| (refusal.limit, refusal.allowed)),
            Some(("memory_bytes", 4 << 20)),
            "{style}"
        );
        assert!(
            refusal.is_some_and(|refusal| refusal.observed > refusal.allowed),
            "{style}"
        );
    }
}

#[test]
fn a_scalar_larger_than_the_budget_has_left_is_refused_by_memory() {
    let mut limits = plain();
    limits.memory_bytes = 4 << 20;
    // Many nodes first, then a scalar below its own limit that the rest of the budget cannot decode.
    let mappings = repeated(20_000, |text, i| {
        let _ = writeln!(text, "k{i}: [{i}]");
    });
    let input = format!("{mappings}text: |\n{}", "  line of text\n".repeat(60_000));
    let _ = take_refusal();
    let error = refusal(Document::parse(input.as_bytes(), &limits));
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(
        take_refusal().map(|refusal| refusal.limit),
        Some("memory_bytes")
    );
}

#[test]
fn duplicate_keys_of_a_wide_mapping_are_refused_where_they_occur() {
    for width in [3, 16, 17, 100, 5_000] {
        let mut input = repeated(width, |text, i| {
            let _ = writeln!(text, "k{i}: {i}");
        });
        let duplicate = input.len();
        input.push_str("k1: 0\n");
        let error = refusal(Document::parse(input.as_bytes(), &plain()));
        assert_eq!(
            (error.code, error.message.as_str()),
            ("duplicate_key", "duplicate YAML string key"),
            "{width}"
        );
        assert_eq!(error.offset, Some(duplicate as u64), "{width}");
        // Quoted and aliased spellings of one name are one name.
        let quoted = input.replace("k1: 0\n", "\"k\\x31\": 0\n");
        assert_eq!(
            refusal(Document::parse(quoted.as_bytes(), &plain())).code,
            "duplicate_key"
        );
        let distinct = input.replace("k1: 0\n", "k1x: 0\n");
        assert!(Document::parse(distinct.as_bytes(), &plain()).is_ok());
    }
    let aliased = "a: &k k1\nk1: 1\n*k : 2\n";
    assert_eq!(
        refusal(Document::parse(aliased.as_bytes(), &plain())).code,
        "duplicate_key"
    );
}

#[test]
fn aliases_resolve_to_their_latest_complete_anchor() -> regen_core::Result<()> {
    let document = Document::parse(b"a: &x 1\nb: *x\nc: &x 2\nd: *x\n", &plain())?;
    let json = document.to_json_checked(&plain(), &regen_core::NeverCancel)?;
    assert_eq!(json, br#"{"a":1,"b":1,"c":2,"d":2}"#);
    let error = refusal(Document::parse(b"a: &x [*x]\n", &plain()));
    assert_eq!(error.code, "yaml_alias_cycle");
    // An alias to an anchor not yet defined is refused by the parser library, as before.
    let error = refusal(Document::parse(b"a: *y\nb: &y 1\n", &plain()));
    assert_eq!(error.code, "yaml_syntax");
    Ok(())
}

#[test]
fn a_long_escape_crossing_the_scalar_extent_is_not_a_syntax_error() {
    for escape in [r"\U0001F600", r"\uD83D\uDE00"] {
        let source = format!("\"{}{escape}\"", "a".repeat(16));
        let mut options = granit_parser::Options::default();
        options.scalar_extent = Some(granit_parser::ScalarExtent::new(20));
        let mut parser = granit_parser::Parser::new_from_str_with_options(&source, options);
        let error = std::iter::from_fn(|| parser.next_event()).find_map(Result::err);
        assert!(matches!(
            error.as_ref().map(granit_parser::ScanError::kind),
            Some(granit_parser::ErrorKind::ScalarExtentExceeded { bytes: 20 })
        ));
    }
}

#[test]
fn a_block_scalar_header_comment_is_not_scalar_storage() -> regen_core::Result<()> {
    let text = format!("x: | #{}\n  y\n", "a".repeat(1 << 20));
    let limits = Limits {
        memory_bytes: 2 << 20,
        ..plain()
    };
    let doc = Document::parse(text.as_bytes(), &limits)?;
    assert_eq!(
        doc.to_json_checked(&limits, &regen_core::NeverCancel)?,
        br#"{"x":"y\n"}"#
    );
    Ok(())
}
