// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "toml")]
//! Admission, unit counting and diagnostics on the sampled TOML shapes.
mod common;
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_formats::{
    measure::laws::toml_value_difference,
    source::RunPath,
    toml::{Document, compare},
};
use std::{cell::Cell, fmt::Write as _};

/// The refusal of a parse that must refuse, or a stand-in that the assertions after it reject.
fn refusal<T>(result: regen_core::Result<T>) -> regen_core::Error {
    result
        .err()
        .unwrap_or_else(|| regen_core::Error::invalid("accepted", "the document was accepted"))
}
fn plain() -> Limits {
    RunPath::Plain.limits(&Limits::bounded())
}
/// The generator's record shape (`examples/transformations/scale_inputs.py`) until `target` bytes.
fn records(target: usize) -> String {
    let mut out = String::new();
    let mut i = 0;
    while out.len() < target {
        let _ = write!(
            out,
            "[[module.requirements]]\nid=\"R{i:07}\"\nmodule={}\ntext=\"Module {}, channel Δ{}: verify the sensor output at {} °C.\"\npriority={}\nverifies=[\"R{:07}\"]\nsamples=[[[[[[[[{}]]]]]]]]\nvalid=true\nreading={}.25\n",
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

#[test]
fn dotted_keys_extend_only_dotted_parents() -> regen_core::Result<()> {
    for key in ["b.d", "b.e.f"] {
        let input = format!("[a.b.c]\nx = 1\n[a]\n{key} = 2");
        assert_eq!(
            refusal(Document::parse(input.as_bytes(), &plain())).code,
            "toml_syntax"
        );
    }
    Document::parse(b"[a]\nb.c.d = 1\nb.c.e = 2", &plain())?;
    Ok(())
}

#[test]
fn preflight_honors_the_selected_parser_depth() -> regen_core::Result<()> {
    let source = format!("v={}{}", "[".repeat(65), "]".repeat(65));
    assert_eq!(
        refusal(Document::parse(source.as_bytes(), &plain())).offset,
        Some(66)
    );
    let maximum = Limits {
        depth: 128,
        ..plain()
    };
    Document::parse(source.as_bytes(), &maximum)?;
    assert_eq!(
        refusal(Document::parse(
            b"x=1",
            &Limits {
                depth: 129,
                ..maximum
            }
        ))
        .code,
        "limit_exceeded"
    );
    for limits in [plain(), Limits::bounded()] {
        let limits = Limits {
            depth: 80,
            ..limits
        };
        Document::parse(source.as_bytes(), &limits)?;
        let too_deep = format!("v={}{}", "[".repeat(81), "]".repeat(81));
        assert_eq!(
            refusal(Document::parse(too_deep.as_bytes(), &limits)).offset,
            Some(82)
        );
    }
    Ok(())
}

#[test]
fn toml_values_locates_the_first_changed_kind_spelling_or_order() -> regen_core::Result<()> {
    for (left, right, path, reason) in [
        ("v = [1, 0.0]", "v = [1.0, 0.0]", "/v/0", "value_kind"),
        ("v = [1, -0.0]", "v = [1, 0.0]", "/v/1", "number_spelling"),
        ("v = [1, 2]", "v = [2, 1]", "/v/0", "number_spelling"),
        (
            "v = { \"a/~\" = true, b = true }",
            "v = { b = true, \"a/~\" = true }",
            "/v/a~1~0",
            "member_name_or_order",
        ),
    ] {
        let difference =
            toml_value_difference(left.as_bytes(), right.as_bytes(), &plain(), &NeverCancel)?;
        assert_eq!(
            difference.as_ref().and_then(|found| found.path.as_deref()),
            Some(path),
        );
        assert_eq!(difference.map(|found| found.reason), Some(reason));
    }
    assert!(
        toml_value_difference(
            b"# not part of the relation\n[v]\nn = 1e+2\na = []\n",
            b"v={n=1e+2,a=[]}",
            &plain(),
            &NeverCancel,
        )?
        .is_none()
    );
    Ok(())
}

#[test]
fn a_document_of_more_than_a_megabyte_parses_under_the_default_budget() -> regen_core::Result<()> {
    let input = records(1_250_000);
    let document = Document::parse(input.as_bytes(), &plain())?;
    let root = document.root();
    let table = root.as_table_like();
    assert_eq!(table.map(|t| t.iter().len()), Some(1));
    let first = table.and_then(|t| t.iter_spanned().next());
    assert_eq!(first.map(|(key, _)| key.span()), Some(2..8));
    assert!(root.get("module").is_some());
    // The evidence path still counts the document's units against their ceiling.
    let mut evidence = Limits::bounded();
    evidence.units = 1000;
    assert_eq!(
        refusal(Document::parse(input.as_bytes(), &evidence)).disposition,
        Disposition::LimitExceeded
    );
    Ok(())
}

#[test]
fn a_document_beyond_the_budget_is_refused_before_growing_storage() {
    let input = records(200_000);
    let mut limits = plain();
    limits.memory_bytes = 1 << 20;
    let error = refusal(Document::parse(input.as_bytes(), &limits));
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert!(
        ["TOML parser storage", "TOML tree storage"].contains(&error.message.as_str()),
        "{}",
        error.message
    );
    let refusal = regen_formats::source::Refusal::of(&error);
    assert_eq!(
        refusal.map(|refusal| (refusal.limit, refusal.allowed)),
        Some(("memory_bytes", 1 << 20))
    );
    assert!(refusal.is_some_and(|refusal| refusal.observed > refusal.allowed));
}

struct CancelAfter(Cell<usize>);
impl Cancellation for CancelAfter {
    fn is_cancelled(&self) -> bool {
        let remaining = self.0.get();
        self.0.set(remaining.saturating_sub(1));
        remaining == 0
    }
}

#[test]
fn comparison_shares_memory_and_checks_cancellation_while_walking() -> regen_core::Result<()> {
    let limits = Limits {
        memory_bytes: 65536,
        ..plain()
    };
    let policy = common::policy();
    let input = format!("s='{}'\na=[1,2,3]", "x".repeat(6000));
    let bytes = input.as_bytes();
    assert!(compare(bytes, bytes, &policy, &limits, &NeverCancel)?);
    let larger = records(12_000);
    let error = refusal(compare(
        bytes,
        larger.as_bytes(),
        &policy,
        &limits,
        &NeverCancel,
    ));
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert!(
        regen_formats::source::Refusal::of(&error).is_some_and(|r| r.limit == "memory_bytes"
            && r.allowed == limits.memory_bytes / 2
            && r.observed > r.allowed)
    );

    // Allow both parses to finish, then cancel during tree comparison.
    let counter = CancelAfter(Cell::new(usize::MAX));
    let mut half = limits;
    half.memory_bytes /= 2;
    Document::parse_with_cancel(bytes, &half, &counter)?;
    let cancel = CancelAfter(Cell::new(2 * (usize::MAX - counter.0.get()) + 1));
    let error = refusal(compare(bytes, bytes, &policy, &limits, &cancel));
    assert_eq!(error.disposition, Disposition::Cancelled);
    Ok(())
}

#[test]
fn invalid_escape_recovery_is_a_syntax_error_with_a_source_offset() {
    for input in [r#"s = "\a\a\a\a""#, r#"s = "\x""#] {
        let error = refusal(Document::parse(input.as_bytes(), &plain()));
        assert_eq!(error.disposition, Disposition::InvalidInput);
        assert_eq!(error.code, "toml_syntax");
        assert!(matches!(error.offset, Some(5..=7)), "{error:?}");
        assert!(regen_formats::source::Refusal::of(&error).is_none());
    }
}

#[test]
fn later_grammar_errors_do_not_mask_a_refusal_or_cancellation() {
    let limits = Limits {
        memory_bytes: 65536,
        ..plain()
    };
    let input = format!("s='{}'\ninvalid = ]", "x".repeat(16384));
    let error = refusal(Document::parse(input.as_bytes(), &limits));
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert!(
        regen_formats::source::Refusal::of(&error).is_some_and(|r| r.limit == "scalar_bytes"
            && r.what == "TOML scalar"
            && r.allowed == 16384
            && r.observed == 16386)
    );

    let input = format!("s=[{}1]\ninvalid = ]", "1,".repeat(100));
    let cancel = CancelAfter(Cell::new(32));
    let error = refusal(Document::parse_with_cancel(
        input.as_bytes(),
        &limits,
        &cancel,
    ));
    assert_eq!(error.disposition, Disposition::Cancelled);
}

#[test]
fn syntax_and_nesting_are_refused_as_before() {
    for (input, code) in [
        ("a = 1\na = 2\n", "toml_syntax"),
        ("a = [1,\n", "toml_syntax"),
        ("x = { a\n= 1 }\n", "toml_inline_pair_layout"),
    ] {
        assert_eq!(
            refusal(Document::parse(input.as_bytes(), &plain())).code,
            code,
            "{input}"
        );
    }
    let deep = format!("x={}{}\n", "[".repeat(65), "]".repeat(65));
    let error = refusal(Document::parse(deep.as_bytes(), &plain()));
    assert_eq!(
        (error.disposition, error.message.as_str()),
        (Disposition::LimitExceeded, "TOML lexical nesting")
    );
}

#[test]
fn headers_preserve_children_and_follow_the_last_array_element() -> regen_core::Result<()> {
    let source = b"[a.b]\nx=1\n[c]\ny=2\n[a]\nz=3\n[[row]]\n[row.detail]\nx=4\n[[row]]\nrow.x=5\n";
    let limits = plain();
    let document = Document::parse(source, &limits)?;
    assert_eq!(
        document.to_json_checked(&limits, &NeverCancel)?,
        br#"{"c":{"y":2},"a":{"b":{"x":1},"z":3},"row":[{"detail":{"x":4}},{"row":{"x":5}}]}"#
    );
    Ok(())
}

#[test]
fn closed_tables_static_arrays_and_decoded_duplicate_names_refuse_at_the_key() {
    for (first, second) in [
        ("v={a=1}", "v.b=2"),
        ("v=[{}]", "[[v]]"),
        ("v.a=1", "[v]"),
        ("[v]", "[v]"),
        ("[[v]]", "[v]"),
        ("v=1", "\"\\u0076\"=2"),
    ] {
        let input = format!("{first}\n{second}\n");
        let error = refusal(Document::parse(input.as_bytes(), &plain()));
        assert_eq!(error.code, "toml_syntax", "{input}");
        assert_eq!(
            error.offset,
            Some((first.len() + 1 + second.len() - second.trim_start_matches('[').len()) as u64),
            "{input}"
        );
    }
}

#[test]
fn wide_table_detects_an_escaped_duplicate_across_token_batches() {
    let mut input = String::new();
    for index in 0..2048 {
        let _ = writeln!(input, "k{index}=true");
    }
    let offset = input.len() as u64;
    input.push_str("\"\\u006b0\"=false");
    let error = refusal(Document::parse(input.as_bytes(), &plain()));
    assert_eq!((error.code, error.offset), ("toml_syntax", Some(offset)));
}

#[test]
fn single_scalar_ceiling_precedes_decoding() {
    let mut limits = plain();
    limits.memory_bytes = 65536;
    for input in [
        format!("s='{}'", "x".repeat(16384)),
        format!("s=\"{}\"", "\\t".repeat(8192)),
        format!("{}=1", "x".repeat(16385)),
    ] {
        let error = refusal(Document::parse(input.as_bytes(), &limits));
        assert_eq!(error.disposition, Disposition::LimitExceeded);
        assert!(
            regen_formats::source::Refusal::of(&error).is_some_and(|r| r.limit == "scalar_bytes"
                && r.allowed == 16384
                && r.observed > r.allowed)
        );
    }
}
